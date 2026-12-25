#!/usr/bin/env python3
"""A stand-in for `katokbridge mcp` that answers with a made-up room, for the README demo.

The recording runs the real Claude Code against this file, so no real chat is on screen.
"""
import json
import sys

KO = len(sys.argv) > 1 and sys.argv[1] == "ko"
ROOM = "프로젝트 팀" if KO else "Project team"
CHAT = [
    ("민수", "10:02", "시안 확인했어요. 로고만 조금 키워 주세요"),
    ("지은", "10:05", "저는 좋아요 👍"),
    ("민수", "10:11", "내일 회의 자료는 오늘 6시까지 올려 주실 수 있나요?"),
    ("현우", "10:20", "점심 뭐 드세요"),
    ("지은", "10:31", "견적서 최종본 메일로 한 번만 더 보내 주세요"),
]
if not KO:
    CHAT = [
        ("Minsu", "10:02", "시안 확인했어요. 로고만 조금 키워 주세요"),
        ("Jieun", "10:05", "저는 좋아요 👍"),
        ("Minsu", "10:11", "내일 회의 자료는 오늘 6시까지 올려 주실 수 있나요?"),
        ("Hyunwoo", "10:20", "점심 뭐 드세요"),
        ("Jieun", "10:31", "견적서 최종본 메일로 한 번만 더 보내 주세요"),
    ]
TOOLS = [
    {"name": "kakao_chats", "description": "List KakaoTalk rooms.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "kakao_read", "description": "Read recent messages of one KakaoTalk room.",
     "inputSchema": {"type": "object", "properties": {"chat": {"type": "string"}}, "required": ["chat"]}},
]
for line in sys.stdin:
    call = json.loads(line)
    if "id" not in call:
        continue
    method, answer = call["method"], {}
    if method == "initialize":
        answer = {"protocolVersion": call["params"]["protocolVersion"], "capabilities": {"tools": {}},
                  "serverInfo": {"name": "katokbridge", "version": "demo"}}
    elif method == "tools/list":
        answer = {"tools": TOOLS}
    elif method == "tools/call":
        body = {"chats": [ROOM]} if call["params"]["name"] == "kakao_chats" else {
            "chat": ROOM, "messages": [{"sender": s, "time": t, "text": m} for s, t, m in CHAT]}
        answer = {"content": [{"type": "text", "text": json.dumps(body, ensure_ascii=False)}]}
    print(json.dumps({"jsonrpc": "2.0", "id": call["id"], "result": answer}, ensure_ascii=False), flush=True)
