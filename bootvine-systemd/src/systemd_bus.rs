use std::{
    fmt::{self, Display, Formatter},
    future::Future,
    io::ErrorKind,
    iter, mem,
    num::NonZeroUsize,
    path::Path,
    pin::pin,
    time::Duration,
};

use bootvine_screen::boot_model::{BootProgress, Scope};
use futures::{FutureExt, Stream, StreamExt, future::select};
use rustix::process::getuid;
use serde::Serialize;
use tokio::{net::UnixStream, time::timeout};
use tracing::warn;
use zbus::{
    Connection, DynamicType, MatchRule, Message, MessageStream, OwnedObjectPath,
    connection::Builder as ConnectionBuilder, message::Type as MessageType, proxy::CacheProperties,
    wire::DynamicDeserialize,
};
use zbus_systemd::systemd1::{JobProxy, ManagerProxy, UnitProxy};

use crate::{
    descriptor_streams::{CarriedItem, unfold_carrying},
    failure_reason::ReportedFailure,
    link_error::LinkFailure,
    private_socket::SystemdPrivateSocket,
    systemd_terms::{
        Activity, BootChange, BootvineUnitKey, JobId, JobResult, JobType, ManagerInstance,
        SystemState, SystemdManagerReport, UnitFacts, UserId,
    },
    unit_properties::{
        UnitKindProperties, UnitProperties, kind_interface, unit_facts_from, unit_id,
    },
};

const DESTINATION: &str = "org.freedesktop.systemd1";
const MANAGER_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER_INTERFACE: &str = "org.freedesktop.systemd1.Manager";
const UNIT_INTERFACE: &str = "org.freedesktop.systemd1.Unit";
const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";
const PRIVATE_SOCKET: &str = "/run/systemd/private";
const USER_RUNTIME_DIRECTORY: &str = "/run/user";
const USER_PRIVATE_SOCKET: &str = "systemd/private";
const SIGNAL_QUEUE_CAPACITY: NonZeroUsize = NonZeroUsize::new(4096).expect("4096 is not zero");
const CALL_TIMEOUT: Duration = Duration::from_secs(1);

pub(crate) enum SignalBatch {
    Open(Vec<Signal>),
    Closed(Vec<Signal>),
}

pub(crate) enum Signal {
    JobNew {
        id: JobId,
        job: OwnedObjectPath,
        unit: BootvineUnitKey,
    },
    JobRemoved {
        id: JobId,
        unit: BootvineUnitKey,
        result: JobResult,
    },
    UnitChanged {
        path: OwnedObjectPath,
        activity: Activity,
    },
    BootFinished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UserspaceStart {
    Reported(Duration),
    Unreported,
}

pub(crate) struct FetchedUnit {
    pub(crate) path: OwnedObjectPath,
    pub(crate) facts: UnitFacts,
    pub(crate) activity: Activity,
}

pub(crate) enum UnitLookup {
    Loaded(Box<FetchedUnit>),
    NotLoaded,
}

enum BusMessage {
    Signal(Signal),
    Unrelated,
}

pub(crate) enum JobOrdering {
    Ordered(Vec<JobListing>),
    JobGone,
}

pub(crate) struct JobListing {
    pub(crate) id: JobId,
    pub(crate) unit: BootvineUnitKey,
    pub(crate) kind: JobType,
}

type ListedJob = (
    u32,
    String,
    String,
    String,
    OwnedObjectPath,
    OwnedObjectPath,
);

impl ManagerInstance {
    fn listed_job(
        self,
        (id, unit, kind, _job_state, _job_path, _unit_path): ListedJob,
    ) -> JobListing {
        JobListing {
            id: JobId::from(id),
            unit: self.unit_named(&unit),
            kind: JobType::from(kind.as_str()),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum StatusOutput {
    Silent,
    Configured,
}

impl StatusOutput {
    fn show_status_mode(self) -> &'static str {
        match self {
            Self::Silent => "no",
            Self::Configured => "",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum BusTransport {
    PrivateSocket,
    MessageBus,
}

impl Display for BusTransport {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::PrivateSocket => "the private socket",
            Self::MessageBus => "the bus",
        })
    }
}

#[derive(Clone, Copy)]
enum SignalStreamState {
    Open,
    Ended,
}

enum SignalArrival {
    Message(zbus::Result<Message>),
    StreamEnded,
}

impl From<Option<zbus::Result<Message>>> for SignalArrival {
    fn from(next_message: Option<zbus::Result<Message>>) -> Self {
        match next_message {
            Some(message) => Self::Message(message),
            None => Self::StreamEnded,
        }
    }
}

enum CallProgress<Answer> {
    Answered(Answer),
    SignalArrived(SignalArrival),
}

async fn private_socket_connection(socket: &Path) -> Result<Connection, LinkFailure> {
    let stream = UnixStream::connect(socket)
        .await
        .map_err(LinkFailure::PrivateSocket)?;
    Ok(ConnectionBuilder::socket(SystemdPrivateSocket(stream))
        .p2p()
        .build()
        .await?)
}

pub(crate) enum UserManagerLink {
    Reached(Box<BusConnection>),
    Gone,
}

pub(crate) struct BusConnection {
    connection: Connection,
    manager: ManagerProxy<'static>,
    signal_stream: MessageStream,
    signal_stream_state: SignalStreamState,
    transport: BusTransport,
    manager_instance: ManagerInstance,
    early_signals: Vec<Signal>,
}

impl BusConnection {
    pub(crate) async fn open(scope: Scope) -> Result<Self, LinkFailure> {
        let (connection, transport) = match scope {
            Scope::System => match private_socket_connection(Path::new(PRIVATE_SOCKET)).await {
                Err(LinkFailure::PrivateSocket(unavailable))
                    if matches!(
                        unavailable.kind(),
                        ErrorKind::NotFound
                            | ErrorKind::ConnectionRefused
                            | ErrorKind::PermissionDenied
                    ) =>
                {
                    (
                        ConnectionBuilder::system().build().await?,
                        BusTransport::MessageBus,
                    )
                }
                connected => (connected?, BusTransport::PrivateSocket),
            },
            Scope::User => (
                ConnectionBuilder::session().build().await?,
                BusTransport::MessageBus,
            ),
        };
        Self::watching(
            connection,
            transport,
            match scope {
                Scope::System => ManagerInstance::System,
                Scope::User => ManagerInstance::User(UserId::from(getuid().as_raw())),
            },
        )
        .await
    }

    pub(crate) async fn open_user_manager(user: UserId) -> Result<UserManagerLink, LinkFailure> {
        let socket = Path::new(USER_RUNTIME_DIRECTORY)
            .join(user.to_string())
            .join(USER_PRIVATE_SOCKET);
        let connection = match private_socket_connection(&socket).await {
            Err(LinkFailure::PrivateSocket(unavailable))
                if matches!(
                    unavailable.kind(),
                    ErrorKind::NotFound
                        | ErrorKind::ConnectionRefused
                        | ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(UserManagerLink::Gone);
            }
            connected => connected?,
        };
        Ok(UserManagerLink::Reached(Box::new(
            Self::watching(
                connection,
                BusTransport::PrivateSocket,
                ManagerInstance::User(user),
            )
            .await?,
        )))
    }

    async fn watching(
        connection: Connection,
        transport: BusTransport,
        manager_instance: ManagerInstance,
    ) -> Result<Self, LinkFailure> {
        let signal_rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .path_namespace(MANAGER_PATH)
            .build()?;
        let signal_stream =
            MessageStream::for_match_rule(signal_rule, &connection, Some(SIGNAL_QUEUE_CAPACITY))
                .await?;
        let manager = ManagerProxy::builder(&connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        Ok(Self {
            connection,
            manager,
            signal_stream,
            signal_stream_state: SignalStreamState::Open,
            transport,
            manager_instance,
            early_signals: Vec::new(),
        })
    }

    #[must_use]
    pub(crate) fn manager_instance(&self) -> ManagerInstance {
        self.manager_instance
    }

    #[must_use]
    pub(crate) fn transport(&self) -> BusTransport {
        self.transport
    }

    fn keep_arrived_signal(&mut self, signal_arrival: SignalArrival) -> Result<(), LinkFailure> {
        match signal_arrival {
            SignalArrival::Message(received) => {
                if let BusMessage::Signal(signal) = parse_signal(self.manager_instance, &received?)
                {
                    self.early_signals.push(signal);
                }
            }
            SignalArrival::StreamEnded => self.signal_stream_state = SignalStreamState::Ended,
        }
        Ok(())
    }

    async fn keeping_signals_until<Answer>(
        &mut self,
        answer: impl Future<Output = Answer>,
    ) -> Result<Answer, LinkFailure> {
        let mut answer = pin!(answer);
        loop {
            if let SignalStreamState::Ended = self.signal_stream_state {
                return Ok(answer.await);
            }
            let (call_progress, _) = select(
                answer.as_mut().map(CallProgress::Answered),
                self.signal_stream.next().map(|next_message| {
                    CallProgress::SignalArrived(SignalArrival::from(next_message))
                }),
            )
            .await
            .factor_first();
            match call_progress {
                CallProgress::Answered(call_answer) => return Ok(call_answer),
                CallProgress::SignalArrived(signal_arrival) => {
                    self.keep_arrived_signal(signal_arrival)?;
                }
            }
        }
    }

    async fn answered<Answer>(
        &mut self,
        pending_answer: impl Future<Output = zbus::Result<Answer>>,
    ) -> Result<Answer, LinkFailure> {
        Ok(timeout(CALL_TIMEOUT, self.keeping_signals_until(pending_answer)).await???)
    }

    async fn call<Arguments: Serialize + DynamicType>(
        &mut self,
        path: &str,
        interface: &str,
        member: &str,
        arguments: &Arguments,
    ) -> Result<Message, LinkFailure> {
        let connection = self.connection.clone();
        self.answered(connection.call_method(
            Some(DESTINATION),
            path,
            Some(interface),
            member,
            arguments,
        ))
        .await
    }

    pub(crate) async fn subscribe(&mut self) -> Result<(), LinkFailure> {
        let manager = self.manager.clone();
        self.answered(manager.subscribe()).await
    }

    pub(crate) async fn change_status_output(
        &mut self,
        output: StatusOutput,
    ) -> Result<(), LinkFailure> {
        let manager = self.manager.clone();
        self.answered(manager.set_show_status(output.show_status_mode().to_owned()))
            .await
    }

    pub(crate) async fn default_target(&mut self) -> Result<String, LinkFailure> {
        let manager = self.manager.clone();
        self.answered(manager.get_default_target()).await
    }

    pub(crate) async fn boot_progress(&mut self) -> Result<BootProgress, LinkFailure> {
        let manager = self.manager.clone();
        Ok(
            match self.answered(manager.finish_timestamp_monotonic()).await? {
                0 => BootProgress::InProgress,
                _ => BootProgress::Finished,
            },
        )
    }

    async fn read_manager_report(&mut self) -> Result<SystemdManagerReport, LinkFailure> {
        let manager = self.manager.clone();
        let system_state = self.answered(manager.system_state()).await?;
        Ok(SystemdManagerReport {
            system_state: SystemState::from(system_state.as_str()),
            queued_jobs: self.answered(manager.n_jobs()).await?,
            installed_jobs: self.answered(manager.n_installed_jobs()).await?,
            failed_units: self.answered(manager.n_failed_units()).await?,
        })
    }

    pub(crate) async fn manager_report_changes(&mut self) -> Result<Vec<BootChange>, LinkFailure> {
        match (self.read_manager_report().await, self.signal_stream_state) {
            (Err(LinkFailure::CallTimedOut), _) => Ok(Vec::new()),
            (Err(failure), SignalStreamState::Ended) => {
                warn!(error = %failure, "the manager closed its connection while reporting on itself");
                Err(LinkFailure::Disconnected)
            }
            (read, SignalStreamState::Open | SignalStreamState::Ended) => {
                Ok(vec![BootChange::ReportManager(read?)])
            }
        }
    }

    pub(crate) async fn userspace_start(&mut self) -> Result<UserspaceStart, LinkFailure> {
        let manager = self.manager.clone();
        Ok(
            match self
                .answered(manager.userspace_timestamp_monotonic())
                .await?
            {
                0 => UserspaceStart::Unreported,
                microseconds => UserspaceStart::Reported(Duration::from_micros(microseconds)),
            },
        )
    }

    pub(crate) async fn list_jobs(&mut self) -> Result<Vec<JobListing>, LinkFailure> {
        let manager = self.manager.clone();
        let listed_jobs = self.answered(manager.list_jobs()).await?;
        Ok(listed_jobs
            .into_iter()
            .map(|listed_job| self.manager_instance.listed_job(listed_job))
            .collect())
    }

    pub(crate) async fn jobs_waited_for(&mut self, job: JobId) -> Result<JobOrdering, LinkFailure> {
        let manager = self.manager.clone();
        match self.answered(manager.get_job_before(u32::from(job))).await {
            Err(LinkFailure::NoSuchJob) => Ok(JobOrdering::JobGone),
            listed_jobs => Ok(JobOrdering::Ordered(
                listed_jobs?
                    .into_iter()
                    .map(|listed_job| self.manager_instance.listed_job(listed_job))
                    .collect(),
            )),
        }
    }

    pub(crate) async fn jobs_waiting_on(&mut self, job: JobId) -> Result<JobOrdering, LinkFailure> {
        let manager = self.manager.clone();
        match self.answered(manager.get_job_after(u32::from(job))).await {
            Err(LinkFailure::NoSuchJob) => Ok(JobOrdering::JobGone),
            listed_jobs => Ok(JobOrdering::Ordered(
                listed_jobs?
                    .into_iter()
                    .map(|listed_job| self.manager_instance.listed_job(listed_job))
                    .collect(),
            )),
        }
    }

    pub(crate) async fn job_type(&mut self, job: &OwnedObjectPath) -> Result<JobType, LinkFailure> {
        let connection = self.connection.clone();
        let job_proxy = JobProxy::builder(&connection)
            .path(job.clone())
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        match self.answered(job_proxy.job_type()).await {
            Err(LinkFailure::UnknownObject) => Ok(JobType::Unknown),
            kind => Ok(JobType::from(kind?.as_str())),
        }
    }

    async fn unit_path(&mut self, name: &BootvineUnitKey) -> Result<OwnedObjectPath, LinkFailure> {
        let manager = self.manager.clone();
        self.answered(manager.get_unit(name.to_string())).await
    }

    pub(crate) async fn fetch_unit(
        &mut self,
        name: &BootvineUnitKey,
    ) -> Result<UnitLookup, LinkFailure> {
        let path = match self.unit_path(name).await {
            Err(LinkFailure::NoSuchUnit) => {
                return Ok(UnitLookup::NotLoaded);
            }
            call_answer => call_answer?,
        };
        self.lookup_at(name, path).await
    }

    pub(crate) async fn load_unit(
        &mut self,
        name: &BootvineUnitKey,
    ) -> Result<UnitLookup, LinkFailure> {
        let manager = self.manager.clone();
        let path = self.answered(manager.load_unit(name.to_string())).await?;
        self.lookup_at(name, path).await
    }

    pub(crate) async fn units_ordered_before(
        &mut self,
        unit: &OwnedObjectPath,
    ) -> Result<Vec<BootvineUnitKey>, LinkFailure> {
        let unit_proxy = self.unit_proxy(unit).await?;
        let names = self.answered(unit_proxy.after()).await?;
        Ok(names
            .iter()
            .map(|written_name| self.manager_instance.unit_named(written_name))
            .collect())
    }

    pub(crate) async fn units_ordered_after(
        &mut self,
        unit: &OwnedObjectPath,
    ) -> Result<Vec<BootvineUnitKey>, LinkFailure> {
        let unit_proxy = self.unit_proxy(unit).await?;
        let names = self.answered(unit_proxy.before()).await?;
        Ok(names
            .iter()
            .map(|written_name| self.manager_instance.unit_named(written_name))
            .collect())
    }

    async fn unit_proxy(&self, unit: &OwnedObjectPath) -> Result<UnitProxy<'static>, LinkFailure> {
        Ok(UnitProxy::builder(&self.connection)
            .path(unit.clone())
            .cache_properties(CacheProperties::No)
            .build()
            .await?)
    }

    async fn lookup_at(
        &mut self,
        name: &BootvineUnitKey,
        path: OwnedObjectPath,
    ) -> Result<UnitLookup, LinkFailure> {
        match self.unit_at(name, path).await {
            Err(LinkFailure::UnknownObject) => Ok(UnitLookup::NotLoaded),
            fetched => Ok(UnitLookup::Loaded(Box::new(fetched?))),
        }
    }

    async fn unit_at(
        &mut self,
        name: &BootvineUnitKey,
        path: OwnedObjectPath,
    ) -> Result<FetchedUnit, LinkFailure> {
        let properties: UnitProperties = self.all_properties(&path, UNIT_INTERFACE).await?;
        let kind_properties = match kind_interface(unit_id(name, &properties).name.kind()) {
            Some(interface) => self.all_properties(&path, interface).await?,
            None => UnitKindProperties::default(),
        };
        Ok(FetchedUnit {
            activity: Activity::from(&properties),
            facts: unit_facts_from(name, &properties, &kind_properties),
            path,
        })
    }

    pub(crate) async fn failure_reason(
        &mut self,
        name: &BootvineUnitKey,
    ) -> Result<ReportedFailure, LinkFailure> {
        let Some(interface) = kind_interface(name.name.kind()) else {
            return Ok(ReportedFailure::NotReported);
        };
        let path = match self.unit_path(name).await {
            Err(LinkFailure::NoSuchUnit) => {
                return Ok(ReportedFailure::NotReported);
            }
            call_answer => call_answer?,
        };
        match self.all_properties(&path, interface).await {
            Err(LinkFailure::UnknownObject) => Ok(ReportedFailure::NotReported),
            properties => Ok(ReportedFailure::from(&properties?)),
        }
    }

    async fn all_properties<Properties: for<'body> DynamicDeserialize<'body>>(
        &mut self,
        path: &OwnedObjectPath,
        interface: &str,
    ) -> Result<Properties, LinkFailure> {
        Ok(self
            .call(path.as_str(), PROPERTIES_INTERFACE, "GetAll", &(interface,))
            .await?
            .body()
            .deserialize()?)
    }

    pub(crate) async fn wait_for_signals(&mut self) -> Result<(), LinkFailure> {
        if self.early_signals.is_empty()
            && let SignalStreamState::Open = self.signal_stream_state
        {
            let signal_arrival = SignalArrival::from(self.signal_stream.next().await);
            self.keep_arrived_signal(signal_arrival)?;
        }
        Ok(())
    }

    pub(crate) fn take_signals(&mut self) -> Result<SignalBatch, LinkFailure> {
        let mut stream_state = self.signal_stream_state;
        let arrivals: Vec<SignalArrival> = iter::from_fn(|| match stream_state {
            SignalStreamState::Open => {
                let arrival = SignalArrival::from(self.signal_stream.next().now_or_never()?);
                if let SignalArrival::StreamEnded = arrival {
                    stream_state = SignalStreamState::Ended;
                }
                Some(arrival)
            }
            SignalStreamState::Ended => None,
        })
        .collect();
        arrivals
            .into_iter()
            .try_for_each(|arrival| self.keep_arrived_signal(arrival))?;
        let signals = mem::take(&mut self.early_signals);
        Ok(match self.signal_stream_state {
            SignalStreamState::Open => SignalBatch::Open(signals),
            SignalStreamState::Ended => SignalBatch::Closed(signals),
        })
    }

    async fn next_signals(&mut self) -> Result<SignalBatch, LinkFailure> {
        self.wait_for_signals().await?;
        self.take_signals()
    }

    pub(crate) fn into_signal_batches(
        self,
    ) -> impl Stream<Item = Result<Vec<Signal>, LinkFailure>> {
        unfold_carrying(self, |mut connection| async move {
            match connection.next_signals().await {
                Ok(SignalBatch::Open(signals)) => Some(CarriedItem {
                    item: Ok(signals),
                    state: connection,
                }),
                Ok(SignalBatch::Closed(_)) => None,
                Err(failure) => Some(CarriedItem {
                    item: Err(failure),
                    state: connection,
                }),
            }
        })
    }
}

fn parse_signal(manager: ManagerInstance, message: &Message) -> BusMessage {
    let header = message.header();
    let (MessageType::Signal, Some(interface), Some(member), Some(path)) = (
        header.message_type(),
        header.interface(),
        header.member(),
        header.path(),
    ) else {
        return BusMessage::Unrelated;
    };
    match (interface.as_str(), member.as_str()) {
        (MANAGER_INTERFACE, "JobNew") => {
            let (id, job, unit): (u32, OwnedObjectPath, String) = message
                .body()
                .deserialize()
                .expect("systemd sends JobNew with an id, a job path and a unit name");
            BusMessage::Signal(Signal::JobNew {
                id: JobId::from(id),
                job,
                unit: manager.unit_named(&unit),
            })
        }
        (MANAGER_INTERFACE, "JobRemoved") => {
            let (id, _job, unit, result): (u32, OwnedObjectPath, String, String) =
                message.body().deserialize().expect(
                    "systemd sends JobRemoved with an id, a job path, a unit name and a result",
                );
            BusMessage::Signal(Signal::JobRemoved {
                id: JobId::from(id),
                unit: manager.unit_named(&unit),
                result: JobResult::from(result.as_str()),
            })
        }
        (MANAGER_INTERFACE, "StartupFinished") => BusMessage::Signal(Signal::BootFinished),
        (PROPERTIES_INTERFACE, "PropertiesChanged") => {
            let (changed_interface, changed, _invalidated): (String, UnitProperties, Vec<String>) =
                message.body().deserialize().expect(
                    "PropertiesChanged carries an interface, changed and invalidated properties",
                );
            if changed_interface == UNIT_INTERFACE {
                BusMessage::Signal(Signal::UnitChanged {
                    path: OwnedObjectPath::from(path.to_owned()),
                    activity: Activity::from(&changed),
                })
            } else {
                BusMessage::Unrelated
            }
        }
        _ => BusMessage::Unrelated,
    }
}

#[cfg(test)]
mod tests {
    use futures::future::try_join;
    use tokio::runtime::Builder as RuntimeBuilder;
    use zbus::Guid;

    use super::*;

    struct WatchedManager {
        watching: BusConnection,
        manager_end: Connection,
    }

    async fn watched_silent_manager() -> WatchedManager {
        let (client_end, manager_end) = UnixStream::pair().expect("a socket pair opens");
        let client = ConnectionBuilder::socket(SystemdPrivateSocket(client_end))
            .p2p()
            .build();
        let manager = ConnectionBuilder::unix_stream(
            manager_end
                .into_std()
                .expect("a tokio socket turns back into a std socket"),
        )
        .server(Guid::generate())
        .p2p()
        .build();
        let (client, manager_end) = try_join(client, manager)
            .await
            .expect("the client and the silent manager connect");
        WatchedManager {
            watching: BusConnection::watching(
                client,
                BusTransport::PrivateSocket,
                ManagerInstance::System,
            )
            .await
            .expect("watching a peer needs no answer from it"),
            manager_end,
        }
    }

    fn run_on_tokio<Output>(future: impl Future<Output = Output>) -> Output {
        RuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .expect("a tokio runtime starts")
            .block_on(future)
    }

    #[test]
    fn a_manager_that_does_not_answer_in_time_leaves_the_report_out() {
        run_on_tokio(async {
            let WatchedManager {
                mut watching,
                manager_end: _silent_manager,
            } = watched_silent_manager().await;
            let changes = watching
                .manager_report_changes()
                .await
                .expect("a silent manager is not a failure of the link");
            assert!(changes.is_empty(), "reported {changes:?}");
        });
    }

    #[test]
    fn a_manager_that_closes_its_connection_during_the_report_is_a_disconnect() {
        run_on_tokio(async {
            let WatchedManager {
                mut watching,
                manager_end,
            } = watched_silent_manager().await;
            let closing_manager = tokio::spawn(async move {
                MessageStream::from(&manager_end)
                    .next()
                    .await
                    .expect("the report call reaches the manager")
                    .expect("the report call is a readable message");
                manager_end
                    .close()
                    .await
                    .expect("the manager closes its end");
            });
            let outcome = watching.manager_report_changes().await;
            closing_manager
                .await
                .expect("the manager closed after the call arrived");
            assert!(
                matches!(outcome, Err(LinkFailure::Disconnected)),
                "ended with {outcome:?}"
            );
        });
    }
}
