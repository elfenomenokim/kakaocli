import React from 'react';
import {AbsoluteFill, Easing, Img, interpolate, staticFile, useCurrentFrame, useVideoConfig} from 'remotion';
import {Audio} from '@remotion/media';
import {loadFont} from '@remotion/fonts';
import capture from '../capture.json';

const yellow = '#fee500';
const ink = '#201d15';
const mono = 'Menlo, KakaoDemo, monospace';
const koWrap = {wordBreak: 'keep-all' as const, overflowWrap: 'anywhere' as const};
type Locale = {ko: boolean};
const ease = Easing.bezier(0.18, 0.78, 0.28, 1);
const clamp = {extrapolateLeft: 'clamp' as const, extrapolateRight: 'clamp' as const};
void Promise.all([
  loadFont({family: 'KakaoDemo', url: staticFile('fonts/Pretendard-Regular.woff2'), weight: '400'}),
  loadFont({family: 'KakaoDemo', url: staticFile('fonts/Pretendard-SemiBold.woff2'), weight: '600'}),
  loadFont({family: 'KakaoDemo', url: staticFile('fonts/Pretendard-Bold.woff2'), weight: '700'}),
]);

const palettes = {
  light: {bg: '#f9f7ef', paper: '#fffefa', text: '#26241c', sub: '#5f5a4a', line: '#d9d2bf', mint: '#206442', hi: '#675700', focus: '#fff2a0', shadow: 'rgba(65,47,0,.12)'},
  dark: {bg: '#181a1d', paper: '#222529', text: '#f7f4e8', sub: '#b8bdc6', line: '#42474f', mint: '#a8e4b9', hi: '#ffe46e', focus: '#37330f', shadow: 'rgba(0,0,0,.35)'},
};
type Palette = typeof palettes.light;
const beats = [
  {at: 0, stage: 0, slug: 'INTRO'},
  {at: 3, stage: 1, slug: 'INSTALL'},
  {at: 6, stage: 1, slug: 'SETUP'},
  {at: 10, stage: 1, slug: 'DOCTOR'},
  {at: 14, stage: 2, slug: 'CHATS'},
  {at: 18, stage: 2, slug: 'READ'},
  {at: 23, stage: 3, slug: 'GUARDS'},
  {at: 26, stage: 3, slug: 'SEND'},
  {at: 32, stage: 4, slug: 'PLATFORMS'},
  {at: 35.25, stage: 4, slug: 'BOUNDARY'},
  {at: 37.5, stage: 4, slug: 'SOURCE'},
] as const;

const koBeat: Record<(typeof beats)[number]['slug'], string> = {
  INTRO: '소개', INSTALL: '설치', SETUP: '환경 확인', DOCTOR: '연결 확인', CHATS: '채팅방 목록',
  READ: '메시지 읽기', GUARDS: '전송 전 확인', SEND: '전송과 재확인', PLATFORMS: '지원 환경',
  BOUNDARY: '동작 범위', SOURCE: '소스 코드',
};

const Label = ({children, color}: {children: React.ReactNode; color: string}) => <div style={{fontFamily: mono, fontSize: 15, fontWeight: 600, letterSpacing: 1.2, color}}>{children}</div>;
const Mark = ({size}: {size: number}) => <Img src={staticFile('kakaocli.svg')} style={{width: size, height: size, display: 'block'}} />;
const Pill = ({children}: {children: React.ReactNode}) => <span style={{display: 'inline-block', color: ink, background: yellow, borderRadius: 6, fontFamily: mono, fontSize: 15, fontWeight: 700, padding: '7px 10px'}}>{children}</span>;

function Shell({p, t, ko, command, rows = [], readback, kind, focus = []}: Locale & {
  p: Palette; t: number; command: string | string[]; rows?: string[]; readback?: string;
  kind?: string; focus?: number[];
}) {
  const commands = [command].flat();
  const stop = commands.join('').length;
  const visible = Math.min(stop, Math.max(1, Math.ceil((t - 0.06) * (stop > 55 ? 116 : 77))));
  const typed = (v: string, start: number) => v.slice(0, Math.max(0, visible - start));
  const cmdLine = (str: string, i: number) => <div key={str} style={{color: p.text, fontWeight: 700, marginTop: i ? 5 : 0, paddingLeft: i ? 22 : 0}}>
    {!i && <span style={{color: p.hi, marginRight: 10}}>$</span>}{typed(str, commands.slice(0, i).join('').length)}
    {visible < stop && visible > commands.slice(0, i).join('').length && visible <= commands.slice(0, i + 1).join('').length && <span style={{display: 'inline-block', verticalAlign: 'middle', marginLeft: 3, width: 9, height: 18, background: yellow}} />}
  </div>;
  return <div style={{border: `1px solid ${p.line}`, borderRadius: 18, background: p.paper, boxShadow: `0 14px 26px ${p.shadow}`, overflow: 'hidden', marginTop: 22}}>
    <div style={{height: 48, borderBottom: `1px solid ${p.line}`, padding: '0 22px', display: 'flex', alignItems: 'center', justifyContent: 'space-between'}}>
      <div style={{display: 'flex', alignItems: 'center', gap: 9}}>{[yellow, p.line, p.line].map((color, i) => <div key={i} style={{width: 8, height: 8, borderRadius: 8, background: color}} />)}<span style={{marginLeft: 7, color: p.sub, font: `600 15px ${mono}`}}>{ko ? '터미널' : 'Terminal'}</span></div>
      <Label color={p.sub}>{kind}</Label>
    </div>
    <div style={{minHeight: readback ? 237 : 190, padding: readback ? '17px 22px 13px' : '20px 22px 17px', fontFamily: mono, fontSize: 20, lineHeight: 1.3, letterSpacing: -0.4, whiteSpace: 'pre'}}>
      {commands.map(cmdLine)}
      {rows.length > 0 && <div style={{marginTop: 12}}>{rows.map((line, i) => <div key={line} style={{marginBottom: 3, opacity: interpolate(t, [0.77 + i * 0.085, 0.87 + i * 0.085], [0, 1], clamp), color: focus.includes(i) ? p.mint : p.text, fontWeight: focus.includes(i) ? 700 : 400}}>{line}</div>)}</div>}
      {readback && <div style={{opacity: interpolate(t, [2.65, 2.83], [0, 1], clamp), marginTop: 13, paddingTop: 10, borderTop: `1px solid ${p.line}`}}>
        <div style={{fontWeight: 700}}><span style={{color: p.hi, marginRight: 10}}>$</span>kakaocli --android read --chat "Fenok"</div>
        <div style={{marginTop: 7, color: p.mint, fontWeight: 700, opacity: interpolate(t, [3.08, 3.28], [0, 1], clamp)}}>{readback}</div>
      </div>}
    </div>
  </div>;
}

function Phone({p, t, ko, mode}: Locale & {p: Palette; t: number; mode: 'read' | 'send'}) {
  const enter = (at: number) => interpolate(t, [at, at + 0.27], [0, 1], {...clamp, easing: ease});
  const messages = mode === 'read' ? ['Hello from kakaocli!', '확인 후에만 전송합니다', 'Korean proofread done'] : ['Hello from the terminal!'];
  return <div style={{width: 285, justifySelf: 'end', borderRadius: 22, border: `1px solid ${p.line}`, overflow: 'hidden', background: p.paper, boxShadow: `0 14px 26px ${p.shadow}`}}>
    <div style={{padding: '17px 17px 14px', borderBottom: `1px solid ${p.line}`}}>
      <div style={{display: 'flex', alignItems: 'center', gap: 8, fontSize: 19, fontWeight: 700}}><Mark size={28} /> Fenok <span style={{color: p.sub, fontWeight: 400, fontSize: 15, marginLeft: 'auto'}}>{ko ? '나와의 채팅' : 'Self chat'}</span></div>
    </div>
    <div style={{padding: '14px 16px 16px', display: 'flex', flexDirection: 'column', alignItems: 'flex-end', gap: 9, background: p.focus, minHeight: 139}}>
      {messages.map((message, i) => {const show = enter(mode === 'read' ? 0.85 + i * 0.15 : 3.10); return <div key={message} style={{opacity: show, translate: `${(1 - show) * 8}px 0`, color: ink, padding: '9px 12px', background: yellow, borderRadius: '10px 10px 2px 10px', fontSize: 17, fontWeight: 600}}>{message}</div>;})}
      {mode === 'send' && <div style={{fontSize: 15, color: p.mint, fontWeight: 700, opacity: enter(3.34)}}>{ko ? '보낸 메시지 확인' : 'Found in read-back'}</div>}
    </div>
    <div style={{padding: '10px 17px 12px'}}><Label color={p.sub}>{ko ? '예시 화면' : 'Illustration'}</Label></div>
  </div>;
}

function Side({p, tag, main, sub}: {p: Palette; tag: string; main: string; sub: string}) {
  return <div style={{borderLeft: `2px solid ${yellow}`, padding: '5px 0 6px 20px', alignSelf: 'center'}}>
    <Label color={p.hi}>{tag}</Label><div style={{fontSize: 29, fontWeight: 700, lineHeight: 1.06, marginTop: 12, maxWidth: 260, ...koWrap}}>{main}</div><div style={{color: p.sub, fontSize: 21, lineHeight: 1.2, marginTop: 11, ...koWrap}}>{sub}</div>
  </div>;
}

function Head({title, note, p}: {title: string; note?: string; p: Palette}) {
  return <div><h1 style={{fontSize: 64, fontWeight: 700, letterSpacing: -2.8, lineHeight: 1, margin: 0}}>{title}</h1>{note && <div style={{fontSize: 23, marginTop: 9, color: p.sub}}>{note}</div>}</div>;
}

function Intro({p, t, ko}: Locale & {p: Palette; t: number}) {
  return <div style={{height: 407, display: 'grid', gridTemplateColumns: '1fr 368px', alignItems: 'center', columnGap: 54}}>
    <div>
      <Pill>{ko ? '비공식 CLI' : 'UNOFFICIAL CLI'}</Pill>
      <h1 style={{fontSize: 89, letterSpacing: -5, margin: '19px 0 14px', lineHeight: ko ? 1.05 : 0.96}}>{ko ? <>터미널에서 쓰는<br />카카오톡</> : <>KakaoTalk,<br />from your terminal.</>}</h1>
      <div style={{color: p.sub, fontSize: 27, lineHeight: 1.14}}>{ko ? <>채팅방을 찾고, 대화를 원문 그대로 읽고,<br />받는 방을 확인한 뒤 전송합니다.</> : 'Find a room. Read the original text. Send after a check.'}</div>
    </div>
    <div style={{position: 'relative', background: yellow, color: ink, borderRadius: 24, height: 346, display: 'grid', placeItems: 'center', boxShadow: `0 15px 32px ${p.shadow}`}}>
      <div style={{scale: `${interpolate(t, [0, 0.5, 1.15], [0.89, 1.025, 1], {...clamp, easing: ease})}`}}><svg width="213" height="185" viewBox="0 0 96 79" aria-hidden="true"><path fill={ink} d="M48 4C25.9 4 8 18.6 8 36.6c0 10.6 5.9 20 15.1 26.1-1 3.7-3.6 8.9-7.6 12.3-.8.7.1 2 1.1 1.9 6.6-.7 13.3-3.6 17.6-6.6 4.4 1.2 9 1.9 13.8 1.9 22.1 0 40-14.6 40-32.6S70.1 4 48 4Z"/><path d="m30 30 12 8-12 8m18 2h18" fill="none" stroke={yellow} strokeWidth="5" strokeLinecap="round" strokeLinejoin="round"/></svg></div>
      <div style={{position: 'absolute', bottom: 20, left: 21}}><Label color={ink}>{ko ? '터미널 → 카카오톡' : 'TERMINAL → APP'}</Label></div>
    </div>
  </div>;
}

function Guards({p, t, ko}: Locale & {p: Palette; t: number}) {
  const cols = ko
    ? [['안드로이드 공유 화면', '보낼 채팅방 확인', '카카오톡 공유 화면에서 이름이 정확히 일치하는 ‘나와의 채팅’을 고릅니다.'], ['PC 메시지 입력창', '작성 중이면 중단', '채팅방이 맞고 입력창이 비어 있을 때만 글을 넣습니다. -\u2060-\u2060draft는 전송 전에 멈춥니다.']]
    : [['ANDROID PICKER', 'Match the exact room', 'The app’s share picker selects the self chat by title.'], ['DESKTOP COMPOSER', 'Stop if there’s a draft', 'Match the room and verify an empty composer. -\u2060-\u2060draft stops before sending.']];
  return <>
    <Head p={p} title={ko ? '보내기 전에 확인' : 'Check before sending'} note={ko ? '전송은 기본으로 꺼져 있습니다. 기기마다 확인 방식이 다릅니다.' : 'Send is off by default. The guards differ by platform.'} />
    <div style={{display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 22, marginTop: 33}}>{cols.map(([tag, head, body], i) => <div key={tag} style={{background: p.paper, border: `1px solid ${p.line}`, borderRadius: 18, padding: '26px 25px', minHeight: 153, opacity: interpolate(t, [i * 0.17, 0.22 + i * 0.17], [0, 1], clamp)}}>
      <Pill>{tag}</Pill><div style={{fontSize: 34, fontWeight: 700, margin: '17px 0 9px'}}>{head}</div><div style={{fontSize: 22, color: p.sub, ...koWrap}}>{body}</div>
    </div>)}</div>
  </>;
}

function Platforms({p, ko}: Locale & {p: Palette}) {
  const rows = ko ? [
    ['지원 환경', '읽는 방식', '보내는 방식'],
    ['안드로이드', '앱 화면의 글자 (ADB)', '카카오톡 공유 화면'],
    ['macOS', '카카오톡 원문 (손쉬운 사용)', '메시지 입력창'],
    ['Windows', '카카오톡 원문 (복사)', '입력창, 파일 전송 창'],
  ] : [
    ['PLATFORM', 'READS THE APP WITH', 'SENDS THROUGH'],
    ['Android', 'Text on screen (ADB)', 'KakaoTalk share picker'],
    ['macOS', 'Original text (Accessibility)', 'Desktop composer'],
    ['Windows', 'Original text (its own copy)', 'Composer, file dialog'],
  ];
  return <>
    <Head p={p} title={ko ? '세 가지 환경에서 동작' : 'One CLI. Three platforms.'} note={ko ? '쓰던 기기에서 채팅방을 찾고, 메시지를 읽고 보냅니다.' : 'List, read and send on the device you already use.'} />
    <div style={{marginTop: 22, border: `1px solid ${p.line}`, borderRadius: 17, overflow: 'hidden', background: p.paper}}>
      {rows.map(([name, read, send], i) => <div key={name} style={{display: 'grid', gridTemplateColumns: '1fr 1.7fr 1.35fr', alignItems: 'center', fontSize: i ? 25 : 16, padding: '12px 22px', background: i ? p.paper : p.focus, borderBottom: i < 3 ? `1px solid ${p.line}` : 'none', fontWeight: 700}}><div>{name}</div><div style={{fontWeight: i ? 400 : 700}}>{read}</div><div style={{fontWeight: i ? 400 : 700}}>{send}</div></div>)}
    </div>
    <div style={{marginTop: 14, paddingLeft: 12, borderLeft: `2px solid ${yellow}`, color: p.sub, fontSize: 18, lineHeight: 1.32, ...koWrap}}>
      <div><strong style={{color: p.text}}>{ko ? '원문을 읽지 못하면 한 화면을 OCR로 읽습니다.' : 'If the original text cannot be read, one screen is read by OCR.'}</strong></div>
      <div>{ko ? '시험한 기기와 카카오톡 버전은 README에 있습니다.' : 'Tested devices and KakaoTalk versions are in the README.'}</div>
    </div>
  </>;
}

export const KakaoDemo = ({dark, ko = false}: {dark: boolean; ko?: boolean}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();
  const seconds = frame / fps;
  const now = [...beats].reverse().find((beat) => beat.at <= seconds)!;
  const t = seconds - now.at;
  const p = dark ? palettes.dark : palettes.light;
  const slide = (1 - interpolate(t, [0, 0.27], [0, 1], {...clamp, easing: ease})) * 12;
  const screens: Record<string, [string, string, string, string, string, string[]]> = {
    INSTALL: ['Install the CLI', 'Start with a Rust toolchain.', 'cargo install kakaocli', 'WINDOWS', 'Use the release zip', []],
    SETUP: ['See what’s available', 'Preview your setup before writing a config.', 'kakaocli setup --check', 'FIRST RUN', 'Detect the host', capture.setup],
    DOCTOR: ['Check the connection', 'See which read engines the CLI can use.', 'kakaocli doctor', 'ANDROID', 'ADB is present', capture.doctor],
    CHATS: ['List your chats', 'Get the exact titles from the Chats tab.', 'kakaocli --android chats', 'EXCERPT', 'Find the self chat', capture.chats],
    READ: ['Read a room', 'Android reads the open screen. A Mac or Windows PC goes further back.', 'kakaocli --android read --chat "Fenok"', '', '', capture.read],
    SEND: ['Send, then read it back', 'One message to the test account’s own self chat.', '', '', '', capture.send],
  };
  const koScreen: Record<string, [string, string, string, string, string]> = {
    INSTALL: ['kakaocli 설치', 'Rust 개발 도구를 먼저 준비합니다.', '윈도우', '배포용 ZIP 파일 사용', 'ONNX Runtime DLL이 들어 있습니다.'],
    SETUP: ['환경 미리 확인', '설정 파일을 쓰기 전에 사용할 수 있는 기능을 확인합니다.', '처음 실행', '실행 환경 확인', '--check는 설정 파일을 만들지 않습니다.'],
    DOCTOR: ['연결 상태 확인', '메시지를 읽을 때 쓸 수 있는 도구를 확인합니다.', '안드로이드', 'ADB 연결 확인', '안드로이드는 먼저 앱 화면을 직접 조작합니다.'],
    CHATS: ['채팅방 목록 보기', '채팅 탭에서 채팅방 이름을 정확히 확인합니다.', '출력 일부', '나와의 채팅 찾기', '나와의 채팅과 서비스 채팅방만 표시했습니다.'],
    READ: ['채팅방 읽기', '안드로이드는 보이는 화면을, PC는 그 위의 지난 대화까지 읽습니다.', '', '', ''],
    SEND: ['보낸 메시지 다시 읽기', '테스트 계정의 ‘나와의 채팅’에 메시지 한 건을 보냅니다.', '', '', ''],
  };
  const screen = screens[now.slug];
  let content: React.ReactNode;
  if (screen) {
    const [title, note, command, tag, main, rows] = screen;
    const localized = ko ? koScreen[now.slug] : null;
    const mode = now.slug === 'READ' ? 'read' : now.slug === 'SEND' ? 'send' : null;
    const sideCopy: Record<string, string> = {INSTALL: 'It includes the ONNX Runtime DLLs.', SETUP: 'Use --check to preview, not write.', DOCTOR: 'Android UI automation comes first.', CHATS: 'Only self chat and service rooms shown.'};
    const twoLines = ['kakaocli --android send --self --chat "Fenok" \\', '  --text "Hello from the terminal!"'];
    content = <><Head p={p} title={localized?.[0] ?? title} note={localized?.[1] ?? note} />
      <div style={{display: 'grid', gridTemplateColumns: '818px 1fr', gap: 26, alignItems: 'end'}}>
        <Shell p={p} t={t} ko={ko} command={mode === 'send' ? twoLines : command} rows={rows} readback={mode === 'send' ? capture.readback : undefined} kind={now.slug === 'INSTALL' ? (ko ? '실행 명령' : 'COMMAND') : (ko ? '실제 출력 일부' : 'LIVE EXCERPT')} focus={now.slug === 'CHATS' || mode === 'send' ? [0] : []} />
        {mode ? <Phone p={p} t={t} ko={ko} mode={mode} /> : <Side p={p} tag={localized?.[2] ?? tag} main={localized?.[3] ?? main} sub={localized?.[4] ?? sideCopy[now.slug]} />}
      </div>
    </>;
  } else if (now.slug === 'INTRO') content = <Intro p={p} t={t} ko={ko} />;
  else if (now.slug === 'GUARDS') content = <Guards p={p} t={t} ko={ko} />;
  else if (now.slug === 'PLATFORMS') content = <Platforms p={p} ko={ko} />;
  else if (now.slug === 'BOUNDARY') content = <div style={{display: 'flex', flexDirection: 'column', alignItems: 'flex-start', justifyContent: 'center', height: 385}}>
    <Pill>{ko ? '앱 조작 자동화' : 'APP AUTOMATION'}</Pill>
    <h1 style={{fontSize: 87, margin: '18px 0 16px', lineHeight: 0.95, letterSpacing: -4}}>{ko ? '앱 화면을 조작합니다.' : 'It drives the app.'}</h1>
    <div style={{color: p.sub, fontSize: 30, lineHeight: 1.18}}>{ko ? <>메시지를 읽거나 보낼 때 카카오 서버에 직접 접속하지 않습니다.<br />비공개 통신 방식이나 계정 인증 정보, 대화 기록 파일을 쓰지 않습니다.</> : <>To read or send, the CLI does not access Kakao’s servers,<br />private protocol, account credentials or history files.</>}</div>
  </div>;
  else content = <div style={{height: 390, display: 'grid', placeItems: 'center', textAlign: 'center'}}><div>
    <div style={{display: 'flex', justifyContent: 'center'}}><Mark size={112} /></div>
    <h1 style={{fontSize: 103, margin: '2px 0 14px', letterSpacing: -5, lineHeight: 1}}>kakaocli</h1>
    <div style={{background: yellow, color: ink, fontFamily: mono, fontSize: 27, fontWeight: 700, borderRadius: 10, padding: '12px 19px'}}>github.com/elfenomenokim/kakaocli</div>
  </div></div>;
  return <AbsoluteFill lang={ko ? 'ko' : 'en'} style={{backgroundColor: p.bg, color: p.text, fontFamily: 'KakaoDemo, sans-serif'}}>
    <Audio src={staticFile('audio/terminal-score.wav')} />
    <div style={{position: 'absolute', inset: '42px 72px auto', display: 'flex', alignItems: 'center', justifyContent: 'space-between', borderBottom: `1px solid ${p.line}`, paddingBottom: 14}}>
      <div style={{display: 'flex', alignItems: 'center', gap: 8, fontSize: 21, fontWeight: 700}}><Mark size={35} />kakaocli</div>
      <Label color={p.sub}>{ko ? `기능 시연 / ${koBeat[now.slug]}` : `FEATURE DEMO / ${now.slug}`}</Label>
    </div>
    <div key={now.slug} style={{position: 'absolute', inset: '132px 72px auto', translate: `0 ${slide}px`, opacity: interpolate(t, [0, 0.2], [0.72, 1], clamp)}}>{content}</div>
    <div style={{position: 'absolute', inset: 'auto 72px 111px', display: 'grid', gridTemplateColumns: 'repeat(5, 1fr)', gap: 12}}>
      {(ko ? ['소개', '설치·설정', '읽기', '보내기', '지원 환경'] : ['START', 'SET UP', 'READ', 'SEND', 'PLATFORMS']).map((name, i) => <div key={name} style={{borderBottom: `3px solid ${i === now.stage ? yellow : p.line}`, paddingBottom: 9}}><Label color={i === now.stage ? p.hi : p.sub}>{name}</Label></div>)}
    </div>
  </AbsoluteFill>;
};
