*** Settings ***
Library    adh.robot.library.ADHLibrary
Library    helpers.py

*** Variables ***
${CHROME_APP}    chrome.exe
${BASE_URL}      https://lastest.cloud/playground
${IFRAME_MESSAGE_JS}    javascript:(()=>{let f=[...document.querySelectorAll('iframe')].find(x=>x.title==='Level 1 frame');let g=f.contentDocument.querySelector('iframe');let b=[...g.contentDocument.querySelectorAll('button')].find(x=>x.textContent.trim()==='Message the top page');b.click()})()

*** Tasks ***
Complete Drag And Drop
    ${window}=    Open Playground Page    drag-and-drop    Drag & Drop    DRAG & DROP
    Reveal Text In Page    ${window}    Drag each box onto its matching target.
    Drag Named Text To Named Text    ${window}    Box A    Target A
    Drag Named Text To Named Text    ${window}    Box B    Target B
    Drag Named Text To Named Text    ${window}    Box C    Target C
    Text Should Be Visible    ${window}    board complete    timeout=4s
    Click Named Element    ${window}    button    Move step 1 up
    Click Named Element    ${window}    button    Move step 2 up
    Click Named Element    ${window}    button    Move step 2 up
    Text Should Be Visible    ${window}    Correct order!    timeout=4s
    Reveal Text In Page    ${window}    Set it to exactly 75
    Focus Precision Slider    ${window}
    Press Key    ${window}    HOME
    FOR    ${index}    IN RANGE    7
        Press Key    ${window}    PAGEUP
    END
    FOR    ${index}    IN RANGE    5
        Press Key    ${window}    RIGHT
    END
    Text Should Be Visible    ${window}    Exactly 75    timeout=4s
    All Objectives Should Be Done    ${window}    4
    Save Completion Screenshot    ${window}    drag-and-drop-complete.bmp

Complete iFrames
    ${window}=    Open Playground Page    iframes    iFrames    IFRAMES
    Set Named Field    ${window}    textbox    YOUR NAME    Codex RPA
    Click Named Element    ${window}    combobox    RATING
    Press Key    ${window}    END
    Press Key    ${window}    ENTER
    Click Named Element    ${window}    button    Submit feedback
    Text Should Be Visible    ${window}    Frame reported: Codex RPA rated 5/5    timeout=4s
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${token}=    Get Nested Frame Token    ${state}
    Set Named Field    ${window}    textbox    Nested token    ${token}
    Run Javascript In Page    ${window}    ${IFRAME_MESSAGE_JS}
    Text Should Be Visible    ${window}    message crossed two frames    timeout=4s
    Click Named Element    ${window}    button    Verify token
    Text Should Be Visible    ${window}    Token verified    timeout=4s
    All Objectives Should Be Done    ${window}    3
    Save Completion Screenshot    ${window}    iframes-complete.bmp

Complete Shadow DOM
    ${window}=    Open Playground Page    shadow-dom    Shadow DOM    SHADOW DOM
    Set Named Field    ${window}    textbox    SHADOW INPUT    shadow-rpa
    Text Should Be Visible    ${window}    You typed: shadow-rpa    timeout=4s
    FOR    ${index}    IN RANGE    6
        Click Named Element    ${window}    button    Click me (+1)
    END
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    Shadow Counter Should Be At Least    ${state}    5
    Text Should Be Visible    ${window}    This text lives in the light DOM but renders inside the shadow card.    timeout=4s
    All Objectives Should Be Done    ${window}    2
    Save Completion Screenshot    ${window}    shadow-dom-complete.bmp

Complete Tricky Selectors
    ${window}=    Open Playground Page    tricky    Tricky Selectors    TRICKY SELECTORS
    Click Named Element    ${window}    button    Click me by my text, not my id
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${nbsp}=    Find Normalized Named Element    ${state}    button    Submit Order
    Click Element    ${window}    ${nbsp}    verify=none
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${second}=    Find Nth Named Element    ${state}    button    Submit    2
    Click Element    ${window}    ${second}    verify=none
    Text Should Be Visible    ${window}    The link has settled    timeout=6s
    Click Named Element    ${window}    link    Click me when I stop moving
    Reveal Text In Page    ${window}    Remove trap
    Click Covered Button By Observed Point    ${window}
    Text Should Be Visible    ${window}    Intercepted by an invisible overlay    timeout=4s
    All Objectives Should Be Done    ${window}    5
    Save Completion Screenshot    ${window}    tricky-selectors-complete.bmp

*** Keywords ***
Open Playground Page
    [Arguments]    ${route}    ${title_marker}    ${page_marker}
    ${windows}=    List Windows    ${CHROME_APP}
    Should Not Be Empty    ${windows}
    ${window}=    Get Window    app=${CHROME_APP}    title_contains=Lastest
    Run Keyword And Ignore Error    Focus Window    ${window}
    Press Key    ${window}    CTRL+L
    Type Text    ${window}    ${BASE_URL}/${route}    verify=none
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    ${page_marker}    timeout=12s
    ${window}=    Get Window    window=${window}
    Run Keyword And Ignore Error    Focus Window    ${window}
    Window Title Should Contain    ${window}    ${title_marker}    timeout=5s
    RETURN    ${window}

Click Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Click Element    ${window}    ${element}    verify=none
    Sleep    150ms

Set Named Field
    [Arguments]    ${window}    ${role}    ${name}    ${value}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${field}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Set Field Value    ${window}    ${value}    ${field}    verify=none

Reveal Text In Page
    [Arguments]    ${window}    ${text}
    Press Key    ${window}    CTRL+F
    Type Text    ${window}    ${text}    verify=none
    Press Key    ${window}    ESC
    Sleep    300ms

Drag Named Text To Named Text
    [Arguments]    ${window}    ${source_name}    ${target_name}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${source}=    Find Element    ${state}    role=text    name=${source_name}    visible=${True}
    ${target}=    Find Element    ${state}    role=text    name=${target_name}    visible=${True}
    ${start}=    Get Element Center    ${state}    ${source}
    ${end}=    Get Element Center    ${state}    ${target}
    Drag    ${window}    ${start.x}    ${start.y}    ${end.x}    ${end.y}
    Sleep    250ms

Focus Precision Slider
    [Arguments]    ${window}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${slider}=    Find Element    ${state}    role=slider    name=PRECISION SLIDER (0–100)    visible=${True}
    ${point}=    Get Element Center    ${state}    ${slider}
    Click Observed Point    ${window}    ${state}    ${point.x}    ${point.y}    verify=none

Click Covered Button By Observed Point
    [Arguments]    ${window}
    Scroll    ${window}    dy=300
    Sleep    250ms
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${button}=    Find Element    ${state}    role=button    name=Perfectly normal button    visible=${True}
    ${point}=    Get Element Center    ${state}    ${button}
    Click Observed Point    ${window}    ${state}    ${point.x}    ${point.y}    verify=none

Run Javascript In Page
    [Arguments]    ${window}    ${script}
    Press Key    ${window}    CTRL+L
    Type Text    ${window}    ${script}    verify=none
    Press Key    ${window}    ENTER
    Sleep    500ms

Save Completion Screenshot
    [Arguments]    ${window}    ${filename}
    FOR    ${index}    IN RANGE    4
        Scroll    ${window}    dy=-1500
    END
    Sleep    500ms
    ${artifact}=    Capture Screenshot    ${window}
    Save Artifact    ${artifact}    %{ADH_RPA_OUTPUT_DIR}/${filename}

All Objectives Should Be Done
    [Arguments]    ${window}    ${expected}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    Objective Count Should Be Done    ${state}    ${expected}
