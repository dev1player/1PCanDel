//! 한국어/영어 전환. 코드에는 한국어 원문을 쓰고 `tr(lang, "원문")` 으로 감싼다.
//! 번역이 없으면 원문이 그대로 보인다. (UI_Sample 의 Tr() 규칙과 같다.)
use crate::model::Lang;

const EN: &[(&str, &str)] = &[
    ("스캔 시간", "Scan time"),
    ("탐색기에서 열기", "Open in Explorer"),
    ("선택한 폴더 경로가 여기에 표시돼요", "Paths of checked folders appear here"),
    ("탐색기에서 폴더를 열 수 없습니다.", "Could not open the folder in Explorer."),
    ("웹 브라우저를 열 수 없어요. 질문은 클립보드에 복사하고 기본 브라우저로 ChatGPT를 열어요.", "The embedded browser is unavailable. The question is copied to the clipboard and ChatGPT opens in your default browser."),
    ("기본 브라우저를 열 수 없습니다.", "Could not open the default browser."),
    ("스캔 시작", "Start scan"),
    ("스캔 취소", "Cancel scan"),
    ("설정", "Settings"),
    ("새로고침", "Refresh"),
    ("드라이브 확인 중…", "Checking drives…"),
    ("드라이브를 선택하세요", "Select a drive"),
    ("선택할 드라이브 없음", "No drives"),
    ("폴더 경로 (선택 사항)", "Folder path (optional)"),
    ("스캔 범위 용량", "Scanned size"),
    ("분석된 폴더 수", "Folders"),
    ("건너뛴 항목", "Skipped"),
    ("파일 시스템 미확인", "Unknown file system"),
    ("용량 미확인", "Unknown size"),
    ("폴더 트리", "Folder tree"),
    ("용량이 큰 순서", "largest first"),
    ("폴더 검색", "Search folders"),
    ("전체 접기", "Collapse all"),
    ("폴더 이름", "Folder"),
    ("용량", "Size"),
    ("전체 대비 비율", "Share of total"),
    ("접근할 수 없는 항목이 있어 부분 집계했어요.", "Some items were inaccessible, so totals are partial."),
    ("검색어와 일치하는 폴더가 없어요.", "No folders match your search."),
    ("집계할 폴더가 없어요.", "No folders to show."),
    ("선택 해제", "Clear selection"),
    ("구글 검색", "Search Google"),
    ("누르면 선택한 폴더 경로가 구글로 전송되고 기본 브라우저에서 열려요.", "Selected folder paths are sent to Google and opened in your default browser."),
    ("드라이브를 읽고 있어요", "Reading the drive"),
    ("스캔을 준비하고 있어요.", "Preparing the scan."),
    ("드라이브 목록을 불러오고 있어요", "Loading drives"),
    ("스캔은 드라이브를 선택하고 시작 버튼을 누를 때 진행돼요.", "Scanning starts only after you pick a drive and press Start."),
    ("표시할 스캔 결과가 없어요", "No scan results yet"),
    ("드라이브를 고르고 스캔을 시작하면 폴더별 용량을 볼 수 있어요.", "Pick a drive and start a scan to see folder sizes."),
    ("스캔 결과를 불러오고 있어요", "Loading the last scan"),
    ("로컬 드라이브 목록을 확인하고 있어요.", "Checking local drives."),
    ("감지된 로컬 드라이브가 없어요. 연결을 확인하고 목록을 새로고침해 주세요.", "No local drives found. Check the connection and refresh."),
    ("이전에 선택한 드라이브가 목록에 없어요. 다른 드라이브를 선택해 주세요.", "The previously selected drive is gone. Pick another one."),
    ("선택한 드라이브의 전체 폴더 경로를 입력하세요. 상위 폴더 표기는 사용할 수 없어요.", "Enter a full folder path on the selected drive. '..' is not allowed."),
    ("테마", "Theme"),
    ("윈도우 기본", "System"),
    ("라이트", "Light"),
    ("다크", "Dark"),
    ("언어", "Language"),
    ("확인", "OK"),
    ("선택 폴더", "Selected folders"),
    // 백엔드/검증 메시지
    ("다른 스캔이 진행 중입니다. 잠시 후 다시 시도해 주세요.", "Another scan is running. Please try again shortly."),
    ("작업을 완료하지 못했습니다. 다시 시도해 주세요.", "The task could not be completed. Please try again."),
    ("선택한 드라이브 내의 올바른 절대 폴더 경로를 입력해 주세요.", "Enter a valid absolute folder path on the selected drive."),
    ("범위를 읽을 수 없습니다. 경로, 장치 연결, 잠금 또는 읽기 권한을 확인해 주세요.", "The scope could not be read. Check the path, device connection, locks, or read permission."),
    ("연결된 로컬 드라이브를 선택해 주세요.", "Select a connected local drive."),
    ("드라이브 목록을 읽을 수 없습니다. 목록을 새로고침해 주세요.", "Could not read the drive list. Please refresh."),
    ("스캔 결과와 설정을 저장하는 로컬 저장소를 사용할 수 없습니다.", "The local store for scan results and settings is unavailable."),
    ("검색할 폴더를 선택해 주세요.", "Select a folder to search."),
    ("검색어가 너무 깁니다. 선택한 폴더 수를 줄여 주세요.", "The search is too long. Select fewer folders."),
    ("기본 브라우저에서 구글 검색을 열 수 없습니다.", "Could not open Google in the default browser."),
];

pub fn tr<'a>(lang: Lang, ko: &'a str) -> &'a str {
    if lang == Lang::Ko {
        return ko;
    }
    EN.iter().find(|(k, _)| *k == ko).map_or(ko, |(_, en)| *en)
}
