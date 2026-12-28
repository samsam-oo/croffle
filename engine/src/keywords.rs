//! Vocabulary shared by local chat and document matching.

/// Korean particles dropped from the end of a word, longest first.
pub(crate) const PARTICLES: [&str; 21] = [
    "에서", "으로", "에게", "까지", "부터", "처럼", "보다", "하고", "을", "를", "이", "가", "은",
    "는", "의", "에", "로", "와", "과", "도", "만",
];

/// Words that say nothing about a chat's subject: function words, requests,
/// greetings, and dates.
pub(crate) const FILLER: &str = "\
    about after all also and any are because before but can chat chats could did does doesn doing \
    don for from get give had has have hello her hey him his how into isn its let make making \
    may more most much need new not now off one onto our out over please she should some tell \
    than thank thanks that the their them then there these they this those too under use using \
    very want was were what when where which who why will with won would you your \
    am best better good ii iv ok pm \
    add answer build change check create error explain find fix help idea issue list look message \
    note plan problem project question run send set show start stop summary test text thing try \
    update work write \
    today tomorrow yesterday week month year monday tuesday wednesday thursday friday saturday \
    sunday january february march april june july august september october november december \
    그거 그건 그것 그게 그냥 그래 그럼 그리고 근데 같이 거기 계속 나의 내가 네가 누가 누구 다시 다음 \
    대한 대해 때문 많이 말해 모두 모든 무슨 무엇 뭐가 뭔가 뭔지 빨리 아니 아직 어디 어떤 어떻게 언제 \
    얼마 여기 우리 위한 위해 이거 이건 이것 이게 이런 이랑 이번 이제 이해 일단 저거 저건 저것 저게 \
    저기 전체 정도 정말 제가 제일 조금 지난 지금 진짜 가장 통해 하나 하지만 함께 혹시 새로운 \
    뭐야 뭐지 이야기 \
    가능 감사 개선 검토 결과 경우 계획 공유 관련 내용 답변 대화 도움 만들기 메모 목록 문의 문제 방법 \
    변경 보여 부탁 비교 사용 삭제 생각 생성 설명 소개 수정 시작 실행 아이디어 안내 안녕 알려 오류 완료 \
    요약 요청 이유 작성 작업 적용 정리 준비 질문 채팅 처리 처음 추가 추천 테스트 프로젝트 확인 \
    그제 내일 모레 어제 오늘 오전 오후 요즘 월요일 화요일 수요일 목요일 금요일 토요일 일요일 \
    작년 올해 내년";
