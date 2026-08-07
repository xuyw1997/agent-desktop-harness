*** Settings ***
Library    adh.robot.library.ADHLibrary    artifact_policy=explicit    default_timeout=25s
Library    Process
Library    Collections
Library    OperatingSystem
Library    ChallengeLibrary.py    WITH NAME    Challenge
Suite Teardown    Stop ADH Session

*** Variables ***
${EDGE_APP}           exe:C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe
${CHALLENGE_URL}      https://rpachallengeocr.azurewebsites.net/
${CHALLENGE_TITLE}    Automation Challenge - OCR
${EXPOSE_SCRIPT}      javascript:(()=>{document.querySelectorAll('#tableSandbox tbody a').forEach(a=>a.textContent=a.getAttribute('href'))})()

*** Tasks ***
OCR One Sample Invoice
    [Documentation]    Minimal business slice: OCR and parse one visible sample invoice.
    [Tags]    slice
    ${browser}=    Get Or Open Challenge Browser
    ${gate}=    Observe Window    ${browser}    include_screenshot=${TRUE}    include_tree=${TRUE}
    Text Should Be Visible    ${gate}    Download sample invoice 1
    ${sample}=    Find Element    ${gate}    role=link    name_contains=Download sample invoice 1    enabled=${TRUE}    visible=${TRUE}
    Click Element    ${browser}    ${sample}    verify=none
    Window Title Should Contain    ${browser}    .jpg    timeout=10s
    ${text}=    Extract Visible Invoice Text    ${browser}
    ${invoice}=    Challenge.Parse Invoice    ${text}
    Challenge.Write Slice Result    ${invoice}
    Press Key    ${browser}    CTRL+W
    Window Title Should Contain    ${browser}    ${CHALLENGE_TITLE}    timeout=10s

Complete OCR Challenge
    [Documentation]    Complete all three pages and upload the exact challenge CSV.
    [Tags]    challenge    happy-path
    ${browser}=    Get Or Open Challenge Browser
    Reset Challenge Page    ${browser}
    Click Stable Start    ${browser}
    Text Should Be Visible    ${browser}    In Progress    timeout=15s
    Wait For Ready Table    ${browser}
    ${rows}=    Create List
    FOR    ${page}    IN RANGE    1    4
        Navigate To Table Page    ${browser}    ${page}
        ${page_state}=    Wait For Ready Table    ${browser}
        ${page_rows}=    Challenge.Table Rows    ${page_state}    ${page}
        FOR    ${row}    IN    @{page_rows}
            Append To List    ${rows}    ${row}
        END
    END
    Length Should Be    ${rows}    12
    ${eligible}=    Challenge.Eligible Rows    ${rows}
    Should Not Be Empty    ${eligible}
    ${results}=    Create List
    FOR    ${row}    IN    @{eligible}
        Navigate To Table Page    ${browser}    ${row}[page]
        Wait For Ready Table    ${browser}
        Expose Invoice Paths    ${browser}
        ${table}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
        ${invoice_url}=    Challenge.Get Invoice URL    ${table}    ${row}
        Open Invoice URL    ${browser}    ${invoice_url}
        ${ocr_text}=    Extract Visible Invoice Text    ${browser}
        ${invoice}=    Challenge.Parse Invoice    ${ocr_text}
        ${result}=    Challenge.Merge Result    ${row}    ${invoice}
        Append To List    ${results}    ${result}
        Press Key    ${browser}    ALT+LEFT
        Window Title Should Contain    ${browser}    ${CHALLENGE_TITLE}    timeout=15s
        Text Should Be Visible    ${browser}    In Progress    timeout=10s
    END
    ${csv_path}=    Challenge.Write Result CSV    ${results}
    Navigate To Table Page    ${browser}    3
    Upload Challenge CSV    ${browser}    ${csv_path}
    Text Should Be Visible    ${browser}    CONGRATS    timeout=30s
    Text Should Be Visible    ${browser}    You beat the challenge in    timeout=10s
    ${success}=    Observe Window    ${browser}    include_screenshot=${TRUE}    include_tree=${TRUE}
    ${shot}=    Capture Screenshot    ${browser}
    ${final_path}=    Challenge.Output Path    final-screenshot.png
    Save Artifact    ${shot}    ${final_path}
    Challenge.Write Run Report    ${results}    ${csv_path}    ${final_path}    ${success.tree}

*** Keywords ***
Get Or Open Challenge Browser
    ${before}=    List Windows
    ${args}=    Create List    --new-window    ${CHALLENGE_URL}
    Open App    ${EDGE_APP}    args=${args}    wait_for_window=15s
    ${browser}=    Wait Until Keyword Succeeds    15s    500ms    New Challenge Window Should Exist    ${before}
    Focus Window    ${browser}
    ${gate}=    Observe Window    ${browser}    include_screenshot=${TRUE}    include_tree=${TRUE}
    Text Should Be Visible    ${gate}    Automation Challenge
    RETURN    ${browser}

New Challenge Window Should Exist
    [Arguments]    ${before}
    ${after}=    List Windows
    ${browser}=    Challenge.Select New Challenge Window    ${before}    ${after}
    RETURN    ${browser}

Reset Challenge Page
    [Arguments]    ${browser}
    Focus Window    ${browser}
    Press Key    ${browser}    CTRL+L
    Type Text    ${browser}    ${CHALLENGE_URL}
    Press Key    ${browser}    ENTER
    Sleep    1500ms
    Window Title Should Contain    ${browser}    ${CHALLENGE_TITLE}    timeout=15s
    Focus Window    ${browser}
    Wait Until Keyword Succeeds    15s    500ms    Initial Challenge Should Be Ready    ${browser}

Initial Challenge Should Be Ready
    [Arguments]    ${browser}
    ${gate}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    Text Should Be Visible    ${gate}    Download example CSV
    Find Element    ${gate}    role=button    name=START    ancestor_role=document    ancestor_name_contains=${CHALLENGE_TITLE}
    Challenge.Assert Table Ready    ${gate}

Click Stable Start
    [Arguments]    ${browser}
    Wait For Ready Table    ${browser}
    Sleep    700ms
    ${fresh}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    Challenge.Assert Table Ready    ${fresh}
    ${start}=    Find Element    ${fresh}    role=button    name=START    ancestor_role=document    ancestor_name_contains=${CHALLENGE_TITLE}    enabled=${TRUE}    visible=${TRUE}
    Click Element    ${browser}    ${start}    verify=none
    Text Should Be Visible    ${browser}    In Progress    timeout=15s

Wait For Ready Table
    [Arguments]    ${browser}
    ${state}=    Wait Until Keyword Succeeds    15s    500ms    Current Table Should Be Ready    ${browser}
    RETURN    ${state}

Current Table Should Be Ready
    [Arguments]    ${browser}
    ${state}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    Challenge.Assert Table Ready    ${state}
    RETURN    ${state}

Navigate To Table Page
    [Arguments]    ${browser}    ${target_page}
    ${state}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    ${current}=    Challenge.Current Page    ${state}
    IF    ${current} != ${target_page}
        ${page_link}=    Find Element    ${state}    role=link    name=${target_page}    ancestor_role=group    enabled=${TRUE}    visible=${TRUE}
        Click Element    ${browser}    ${page_link}    verify=none
        Wait Until Keyword Succeeds    10s    400ms    Page Should Be Current    ${browser}    ${target_page}
    END

Page Should Be Current
    [Arguments]    ${browser}    ${target_page}
    ${state}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    ${current}=    Challenge.Current Page    ${state}
    Should Be Equal As Integers    ${current}    ${target_page}

Expose Invoice Paths
    [Arguments]    ${browser}
    Focus Window    ${browser}
    Press Key    ${browser}    CTRL+L
    Type Text    ${browser}    ${EXPOSE_SCRIPT}
    Press Key    ${browser}    ENTER
    Wait Until Keyword Succeeds    5s    300ms    Invoice Path Should Be Visible    ${browser}

Invoice Path Should Be Visible
    [Arguments]    ${browser}
    ${state}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    Text Should Be Visible    ${state}    /invoices/

Open Invoice URL
    [Arguments]    ${browser}    ${url}
    Focus Window    ${browser}
    Press Key    ${browser}    CTRL+L
    Type Text    ${browser}    ${url}
    Press Key    ${browser}    ENTER
    Window Title Should Contain    ${browser}    .jpg    timeout=15s
    Wait For Element    ${browser}    role=image    ancestor_role=document    ancestor_name_contains=.jpg    timeout=10s

Extract Visible Invoice Text
    [Arguments]    ${browser}
    Focus Window    ${browser}
    ${source}=    Observe Window    ${browser}    include_screenshot=${TRUE}    include_tree=${TRUE}
    ${image}=    Find Element    ${source}    role=image    ancestor_role=document    ancestor_name_contains=.jpg
    ${rect}=    Get Element Bounds    ${source}    ${image}
    ${display}=    Get Display    window=${browser}
    ${region}=    Project To Desktop    ${source}    ${rect}
    Press Global Key    Win+Shift+T    expected_foreground=${browser}
    Sleep    700ms
    List Windows
    ${desktop}=    Observe Desktop    ${display}
    ${drag}=    Challenge.Drag Coordinates    ${region}    # adh: pure-coordinate-helper
    Drag Desktop    ${desktop}    ${drag}[start_x]    ${drag}[start_y]    ${drag}[end_x]    ${drag}[end_y]
    Sleep    1500ms
    List Windows
    ${overlay}    ${copy_name}=    Find Text Extractor Overlay
    Focus Window    ${overlay}
    ${overlay_state}=    Observe Window    ${overlay}    include_screenshot=${FALSE}    include_tree=${TRUE}
    ${copy}=    Find Element    ${overlay_state}    role=button    name=${copy_name}    enabled=${TRUE}    visible=${TRUE}
    Click Element    ${overlay}    ${copy}    verify=none
    Sleep    400ms
    Text Extractor Overlay Should Be Closed
    ${clipboard}=    Run Process    powershell.exe    -NoProfile    -NonInteractive    -Command    Get-Clipboard -Raw
    Should Be Equal As Integers    ${clipboard.rc}    0
    Should Not Be Empty    ${clipboard.stdout}
    RETURN    ${clipboard.stdout}

Find Text Extractor Overlay
    @{windows}=    List Windows    app=snippingtool.exe
    ${targets}=    Create List
    FOR    ${candidate}    IN    @{windows}
        ${state}=    Observe Window    ${candidate}    include_screenshot=${FALSE}    include_tree=${TRUE}
        ${copy_target}=    Challenge.Copy Target Or None    ${state}
        IF    $copy_target is not None
            ${pair}=    Create List    ${candidate}    ${copy_target}[0]    ${copy_target}[1]
            Append To List    ${targets}    ${pair}
        END
    END
    ${target}=    Challenge.Require One Copy Target    ${targets}
    ${overlay}=    Set Variable    ${target}[0]
    ${name}=    Set Variable    ${target}[2]
    RETURN    ${overlay}    ${name}

Text Extractor Overlay Should Be Closed
    @{windows}=    List Windows    app=snippingtool.exe
    FOR    ${candidate}    IN    @{windows}
        ${state}=    Observe Window    ${candidate}    include_screenshot=${FALSE}    include_tree=${TRUE}
        ${copy_target}=    Challenge.Copy Target Or None    ${state}
        Should Be Equal    ${copy_target}    ${None}    OCR overlay still exposes Copy all text
    END
Upload Challenge CSV
    [Arguments]    ${browser}    ${csv_path}
    Focus Window    ${browser}
    ${page}=    Observe Window    ${browser}    include_screenshot=${TRUE}    include_tree=${TRUE}
    ${choose}=    Challenge.Find Choose File Button    ${page}
    ${before}=    List Windows
    Click Element    ${browser}    ${choose}    verify=none
    Sleep    700ms
    ${after}=    List Windows
    ${dialog}=    Challenge.Select File Dialog    ${before}    ${after}
    Focus Window    ${dialog}
    ${dialog_state}=    Observe Window    ${dialog}    include_screenshot=${TRUE}    include_tree=${TRUE}
    ${file_box}=    Challenge.Find File Name Box    ${dialog_state}
    Set Field Value    ${dialog}    ${csv_path}    ${file_box}    verify=none
    ${fresh}=    Observe Window    ${dialog}    include_screenshot=${FALSE}    include_tree=${TRUE}
    ${open}=    Challenge.Find Dialog Open Button    ${fresh}
    Click Element    ${dialog}    ${open}    verify=none
    ${terminal}=    Wait Until Keyword Succeeds    30s    500ms    Current Challenge Result Should Be Terminal    ${browser}
    Should Be Equal    ${terminal}    success    Challenge completed with terminal status '${terminal}'

Current Challenge Result Should Be Terminal
    [Arguments]    ${browser}
    Focus Window    ${browser}
    ${state}=    Observe Window    ${browser}    include_screenshot=${FALSE}    include_tree=${TRUE}
    ${status}=    Challenge.Challenge Status    ${state}
    Should Not Be Equal    ${status}    pending
    RETURN    ${status}
