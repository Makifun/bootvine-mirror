#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayManager {
    Running,
    NotRunning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleSuccessor {
    Shell,
    FollowingViewer,
    EarlierTerminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusRelease {
    AtShutdown,
    Immediately,
    ByFollowingViewer,
    ByRestartedViewer,
}
