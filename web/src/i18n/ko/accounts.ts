import type { Area } from "../messages";

export default {
  "accounts.title": "AI 계정",
  "accounts.description": "로그인한 AI 계정을 봇의 모델로 연결해요.",
  "accounts.connected": "연결된 계정",
  "accounts.description.order":
    "같은 제공자의 계정도 여러 개 연결할 수 있어요. 사용할 모델과 계정 순서는 봇마다 정해요.",
  "accounts.add": "계정 추가",
  "accounts.empty": "아직 계정이 없어요.",
  "accounts.stale": "AI 계정을 새로 불러오지 못했어요.",
  "accounts.cancel": "취소",

  "accounts.named": "{name} 계정",
  "accounts.actions": "{name} 계정 작업",
  "accounts.signIn": "로그인",
  "accounts.signIn.again": "다시 로그인",
  "accounts.signIn.label": "{name} 로그인",
  "accounts.signedIn": "{name} 계정은 로그인되어 있어요.",
  "accounts.signedOut": "{name} 계정은 로그아웃되어 있어요.",
  "accounts.check": "상태 확인",
  "accounts.check.label": "{name} 상태 확인",
  "accounts.checking": "확인 중…",
  "accounts.rename": "이름 변경",
  "accounts.rename.label": "{name} 이름 변경",
  "accounts.rename.field": "새 이름",
  "accounts.renaming": "이름 변경 중…",
  "accounts.renamed": "이름을 바꿨어요: {name}",
  "accounts.remove": "제거",
  "accounts.remove.label": "{name} 제거",
  "accounts.remove.question": "{name} 계정을 제거할까요?",
  "accounts.remove.confirm": "계정 제거",
  "accounts.remove.keep": "유지",
  "accounts.removing": "제거 중…",
  "accounts.removed": "{name} 계정을 제거했어요.",

  "accounts.new": "새 계정",
  "accounts.new.provider": "제공자",
  "accounts.new.name": "계정 이름",
  "accounts.new.confirm": "추가하고 로그인",

  "accounts.login.close": "로그인 닫기",
  "accounts.login.cancel": "로그인 취소",
  "accounts.login.done": "완료",
  "accounts.login.steps": "로그인 단계",
  "accounts.login.stage.prepare": "준비",
  "accounts.login.stage.signIn": "로그인",
  "accounts.login.stage.verify": "확인",
  "accounts.login.stage.done": "완료",
  "accounts.login.stage.finished": ", 완료됨",
  "accounts.login.stage.stopped": ", 중단됨",
  "accounts.login.creating": "계정 만드는 중…",
  "accounts.login.starting": "로그인 시작하는 중…",
  "accounts.login.waiting": "로그인 기다리는 중…",
  "accounts.login.verifying": "연결 확인 중…",
  "accounts.login.stopping": "로그인 중단하는 중…",
  "accounts.login.cancelled": "로그인을 취소했어요.",
  "accounts.login.failed": "로그인을 마치지 못했어요.",
  "accounts.login.connected": "{provider} 계정을 연결했어요",
  "accounts.login.open": "로그인 페이지 열기",
  "accounts.login.open.failed":
    "브라우저를 열지 못했어요. 아래 로그인 링크를 복사해 주세요.",
  "accounts.login.code": "입력할 코드",
  "accounts.login.code.copy": "코드 복사",
  "accounts.login.link": "로그인 링크",
  "accounts.login.link.copy": "링크 복사",
  "accounts.login.copied": "복사했어요.",
  "accounts.login.copy.refused":
    "브라우저가 복사를 막았어요. 선택된 글자를 직접 복사해 주세요.",
  "accounts.login.pageCode": "로그인 페이지에 나온 코드",
  "accounts.login.pageCode.submit": "코드 제출",

  "accounts.problem.engine": "지금은 엔진을 쓸 수 없어요.",
  "accounts.problem.engine.retry":
    "지금은 엔진을 쓸 수 없어요. 다시 시도해 주세요.",
  "accounts.problem.engine.restart":
    "지금은 엔진을 쓸 수 없어요. 로그인을 다시 시작해 주세요.",
  "accounts.problem.tool": "지금은 이 엔진에서 로그인 도구를 쓸 수 없어요.",
  "accounts.problem.check":
    "지금은 계정을 확인하지 못했어요. 다시 시도해 주세요.",
  "accounts.problem.files":
    "로그인 파일을 삭제하지 못해 계정을 그대로 두었어요. 다시 시도해 주세요.",
  "accounts.problem.name":
    "글자, 숫자, 공백, 마침표, -, _만 써서 1~48자로 입력해 주세요.",
  "accounts.problem.code":
    "코드가 맞지 않아요. 로그인 페이지에서 다시 복사해 주세요.",
  "accounts.problem.refused":
    "엔진이 받아들이지 않았어요. 설정을 다시 열고 시도해 주세요.",
  "accounts.problem.inUse": "사용 중인 계정이에요. 나중에 다시 시도해 주세요.",
  "accounts.problem.busy":
    "계정이 다른 작업을 하고 있어요. 잠시 뒤 다시 시도해 주세요.",
  "accounts.problem.ended": "로그인이 끝났어요. 다시 시작해 주세요.",
  "accounts.problem.gone": "더 이상 없는 계정이에요.",
  "accounts.problem.device": "이 로그인을 시작한 기기에서만 계속할 수 있어요.",
  "accounts.problem.limited": "시도가 너무 많아요. 잠시 뒤 다시 시도해 주세요.",
  "accounts.problem.failed": "로그인하지 못했어요. 다시 시도해 주세요.",
  "accounts.problem.keptNew": "새 계정은 설정에 남겨 두었어요.",
  "accounts.problem.notRemoved":
    "새 계정을 삭제하지 못했어요. 설정에서 제거해 주세요.",
} satisfies Area<"accounts">;
