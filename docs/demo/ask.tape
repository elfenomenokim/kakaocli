# The real Claude Code answers from the made-up room in room.py.
# vhs docs/demo/ask.tape; for the other files change ko, the theme and the output name.
Output docs/demo/ask.gif
Set Shell bash
Set FontSize 20
Set Width 1160
Set Height 400
Set Padding 26
Set Theme "Catppuccin Latte"
Set WindowBar Colorful
Set BorderRadius 10
Set Framerate 12
Set TypingSpeed 0
Hide
Type "source docs/demo/ask-env.sh en"
Enter
Sleep 1s
Show
Set TypingSpeed 45ms
Type "claude -p 'What do people in the Project team room on KakaoTalk want from me?'"
Enter
Wait+Line@90s /^>\s*$/
Sleep 5s
