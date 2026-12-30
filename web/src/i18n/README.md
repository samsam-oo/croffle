# Texts and languages

English and Korean ([ADR 0350](../../../docs/adr/0350-app-languages.md),
proposed). English names the keys and is always loaded; Korean is loaded only
when it is shown.

## Using it

- Put a text in `en/<area>.ts` and `ko/<area>.ts` under `"<area>.<name>"`,
  such as `"chat.table.copy"`. Both are needed: `typecheck` finds a missing key,
  `i18n.test.tsx` a left-over one or another parameter.
- `t("chat.table.copy")` works in components and in plain functions. Keep a
  text that repeats across areas in `common`.
- Parameters are `{name}`: `t("settings.titleOf", { page })`. A number is
  written as in the language; pass an ID as `String(id)`.
- A plural is `{ one: "{count} chat", other: "{count} chats" }`, chosen by the
  number `count`. Korean needs one plain text. Use one `count` per text.
- `tx` is `t` with elements for parameters:
  `tx("chat.sentTo", { name: <b>{name}</b> })`.
- Dates, numbers and lists: `dateFormat`, `numberFormat`, `formatNumber`,
  `relativeTimeFormat`, `listFormat`. Make them once at the top of a module.

A change of the language renders the page again without a reload, so a text
must not be kept from before:

- Never call `t` while a module loads. A table there keeps keys (type
  `PlainKey`), and the component calls `t(entry.title)`.
- In `useMemo`, take `const t = useT()` and name `t` in the dependencies.
- A `memo` component calls `useLocale()` or `useT()`. So does one whose
  element is cached, such as what `Markdown` draws.
- Keep a code or a key in state and stores, not the text.

`croffle/i18n` in the lint checks the first two and `memo` components, as far
as they call `t` themselves. `pnpm --dir web run i18n:untranslated` lists
English that is still in the code; it guesses.

Tests run in English. One that shows Korean sets it back with
`setLocale("en")`.

## 한국어 문체

- 해요체로 짧게 쓴다: "불러오지 못했어요.", "연결을 확인해 주세요."
- 버튼, 메뉴, 제목은 명사나 "-기" 로 끝낸다: "저장", "봇 삭제", "다시 시도",
  "설정으로 돌아가기". 마침표는 문장에만 찍는다.
- 확인은 "삭제할까요?" 처럼 묻는다. "당신", "귀하", "~하십시오" 는 쓰지 않는다.
- 영어 어순을 옮기지 말고 뜻을 쓴다. 할 일이 분명하면 주어를 뺀다.
- 매개변수 뒤에는 받침에 따라 바뀌는 조사(을/를, 이/가, 은/는, 으로/로)를
  붙이지 않는다. "{name} 봇을 삭제할까요?" 처럼 명사를 덧대거나 문장을 바꾼다.
  꼭 붙여야 하면 `particle(name, "이", "가")` 의 결과를 매개변수로 넘긴다.
- 인용은 ‘ ’, 진행 중은 "…" 으로 쓴다. 제품·서비스 이름은 원래대로 둔다:
  Croffle, Claude, 1Password, MCP.

## 용어

| English                    | 한국어                   |
| -------------------------- | ------------------------ |
| bot                        | 봇                       |
| chat, group chat           | 채팅, 그룹 채팅          |
| message, reply             | 메시지, 답장             |
| draft                      | 초안                     |
| folder, pinned             | 폴더, 고정됨             |
| archive, archived chats    | 보관, 보관한 채팅        |
| Inbox                      | 받은 알림                |
| notification               | 알림                     |
| approval, approve, deny    | 승인, 승인, 거부         |
| permission, access         | 권한, 접근 권한          |
| node                       | 노드                     |
| device, pair               | 기기, 연결               |
| engine, server             | 엔진, 서버               |
| skill                      | 스킬                     |
| schedule                   | 예약                     |
| memory                     | 기억                     |
| learning                   | 학습                     |
| Vault                      | 금고                     |
| account, sign in           | 계정, 로그인             |
| channel                    | 채널                     |
| integration, app           | 연동, 앱                 |
| model, effort              | 모델, 추론 강도          |
| usage, limit               | 사용량, 한도             |
| member, friend, invite     | 멤버, 친구, 초대         |
| settings                   | 설정                     |
| browser, screen            | 브라우저, 화면           |
| pairing link               | 연결 링크                |
| workspace                  | 작업 공간                |
| control, take control      | 조작, 직접 조작          |
| revoke, disconnect         | 연결 해제, 연결 끊기     |
| look, personality          | 모습, 성격               |
| note, reminder             | 노트, 리마인더           |
| secure form                | 보안 양식                |
| live view                  | 실시간 보기              |
| Computer use               | 컴퓨터 사용              |
| Manual, Auto               | 수동, 자동               |
| provider                   | 제공자                   |
| credentials, secret        | 인증 정보, 비밀값        |
| context, instructions      | 맥락, 지침               |
| handoff                    | 다른 봇에 맡기기         |
| approval mode, asking mode | 승인 방식, 질문 방식     |
| trusted site               | 신뢰하는 사이트          |
| withdraw access            | 권한 회수                |
| lead                       | 리더                     |
| recipient                  | 받는 사람                |
| fork                       | 포크                     |
| compact (context)          | 압축                     |
| Compact Mode               | 간단히 보기              |
| shared bot                 | 공유받은 봇              |
| organize                   | 정리                     |
| room, host                 | 채팅방, 호스트           |
| private brief, request     | 비공개 지시, 비공개 요청 |
| background command         | 백그라운드 명령          |
| reaction, thread, webhook  | 반응, 스레드, 웹훅       |
| recommended, suggested     | 추천, 제안               |
