# Sourced off screen by the demo tapes: `claude` runs with only the made-up room connected.
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
printf '{"mcpServers":{"katokbridge":{"command":"python3","args":["%s/room.py","%s"]}}}' "$here" "$1" > /tmp/katokbridge-demo.json
claude() {
  (cd /tmp && command claude "$@" --model sonnet --setting-sources "" --strict-mcp-config \
    --mcp-config /tmp/katokbridge-demo.json --allowedTools mcp__katokbridge \
    --append-system-prompt "Plain text for a terminal: no Markdown, at most 5 short lines, in the language of the question." 2>/dev/null)
}
PS1='> '
clear
