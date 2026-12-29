Output recordings/boot-on-kmscon.gif

Require bootvine

Set Shell bash
Set FontFamily "JetBrainsMono Nerd Font Mono"
Set FontSize 22
Set Width 1380
Set Height 980
Set Padding 16
Set Theme "Monokai Vivid"
Set TypingSpeed 0
Set Framerate 10

Hide
Type "clear && bootvine preview boot --sample --look=kmscon"
Enter
Show

Wait+Screen@60s /(?s)─ Stage 2 .*0 running.*0 waiting/
Sleep 2s
Hide
