*** Settings ***
Library    adh.robot.library.ADHLibrary
Library    helpers.py

*** Variables ***
${CHROME_APP}    chrome.exe
${BASE_URL}      https://lastest.cloud/playground
${CONTEXT_MENU_JS}    javascript:(()=>{let e=[...document.querySelectorAll('*')].find(e=>e.children.length===0&&e.textContent.trim()==='Right-click here');e.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,clientX:300,clientY:820,button:2,buttons:2}));})()

*** Tasks ***
Complete Dropdowns And Selects
    ${window}=    Open Playground Page    dropdowns    Dropdowns & Selects    DROPDOWNS & SELECTS
    Select First Native Option    ${window}    FAVORITE BROWSER
    Select Three Tools    ${window}
    Reveal Text In Page    ${window}    Select a country
    Click Visible Named Element    ${window}    button    Select a country…
    Set Partial Named Field    ${window}    combobox    Type to filter    Canada
    Press Key    ${window}    DOWN
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    Canada    timeout=5s
    Click Named Element    ${window}    button    Canada
    Set Partial Named Field    ${window}    combobox    Type to filter    zzzz
    Text Should Be Visible    ${window}    No matches for    timeout=5s
    Text Should Be Visible    ${window}    4/4    timeout=5s
    Save Completion Screenshot    ${window}    dropdowns-selects-complete.png

Complete Dynamic Table
    ${window}=    Open Playground Page    dynamic-table    Dynamic Table    DYNAMIC TABLE
    Set Named Field    ${window}    textbox    Filter runs by name    checkout
    Text Should Be Visible    ${window}    Showing 1–5 of 5 runs    timeout=5s
    Set Named Field    ${window}    textbox    Filter runs by name    ${EMPTY}
    Click Named Element    ${window}    button    failed
    Text Should Be Visible    ${window}    Showing 1–6 of 6 runs    timeout=5s
    Click Named Element    ${window}    button    All
    Reveal Text In Page    ${window}    Showing 1–10 of 47 runs
    Click Visible Named Element    ${window}    button    Page 3
    Text Should Be Visible    ${window}    Showing 21–30 of 47 runs    timeout=5s
    Set Named Field    ${window}    textbox    Filter runs by name    no-such-run-zzzz
    Text Should Be Visible    ${window}    0 runs    timeout=5s
    Text Should Be Visible    ${window}    4/4    timeout=5s
    Save Completion Screenshot    ${window}    dynamic-table-complete.png

Complete QA Cafe
    ${window}=    Open Playground Page    cafe    QA Café    QA CAFÉ
    Click Named Element    ${window}    button    Checkout
    Text Should Be Visible    ${window}    empty    timeout=5s
    Add Cafe Product    ${window}    Espresso
    Add Cafe Product    ${window}    Cappuccino
    Add Cafe Product    ${window}    Flat White
    Set Named Field    ${window}    textbox    Promo code    LASTEST10
    Click Named Element    ${window}    button    Apply
    Text Should Be Visible    ${window}    10%    timeout=5s
    Click Named Element    ${window}    button    Checkout
    Set Named Field    ${window}    textbox    YOUR NAME    Codex RPA
    Select First Native Option    ${window}    TABLE NUMBER
    Click Named Element    ${window}    button    Place order
    Text Should Be Visible    ${window}    Order    timeout=5s
    Text Should Be Visible    ${window}    4/4    timeout=5s
    Save Completion Screenshot    ${window}    qa-cafe-complete.png

Complete Date Picker
    ${window}=    Open Playground Page    date-picker    Date Picker    DATE PICKER
    Click Named Element    ${window}    spinner    Month Pick a date
    Type Text    ${window}    08    verify=none
    Click Named Element    ${window}    spinner    Day Pick a date
    Type Text    ${window}    05    verify=none
    Click Named Element    ${window}    spinner    Year Pick a date
    Type Text    ${window}    2026    verify=none
    Click Named Element    ${window}    button    Confirm
    Click Calendar Day    ${window}    CUSTOM CALENDAR    No date selected yet.    5
    Click Calendar Day    ${window}    DATE RANGE (CHECK-IN / CHECK-OUT)    First click sets check-in    10
    Click Calendar Day    ${window}    DATE RANGE (CHECK-IN / CHECK-OUT)    First click sets check-in    14
    Text Should Be Visible    ${window}    4/4    timeout=5s
    Save Completion Screenshot    ${window}    date-picker-complete.png

Complete Alerts And Dialogs
    ${window}=    Open Playground Page    alerts-dialogs    Alerts & Dialogs    ALERTS & DIALOGS
    Click Visible Named Element    ${window}    button    Trigger alert
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    Trigger confirm    timeout=5s
    Click Visible Named Element    ${window}    button    Trigger confirm
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    Trigger prompt    timeout=5s
    Click Visible Named Element    ${window}    button    Trigger prompt
    Set Named Field    ${window}    textbox    What is your name?    Codex RPA
    Press Key    ${window}    ENTER
    Reveal Text In Page    ${window}    Open modal
    Click Visible Named Element    ${window}    button    Open modal
    Set Named Field    ${window}    textbox    SUITE NAME    Medium suite
    Click Named Element    ${window}    button    Save
    Reveal Text In Page    ${window}    Success toast
    Click Visible Named Element    ${window}    button    Success toast
    Text Should Be Visible    ${window}    5/5    timeout=5s
    Save Completion Screenshot    ${window}    alerts-dialogs-complete.png

Complete Dynamic Waits
    ${window}=    Open Playground Page    waits    Dynamic Waits    DYNAMIC WAITS
    Click Named Element    ${window}    button    Show element in 5 seconds
    Text Should Be Visible    ${window}    I appeared after 5 seconds.    timeout=7s
    Click Named Element    ${window}    button    Load data
    Text Should Be Visible    ${window}    3 records loaded    timeout=5s
    Click Named Element    ${window}    button    Start
    Stop Progress Near 75    ${window}
    Click Named Element    ${window}    button    Arm (4s)
    Wait Until Keyword Succeeds    6s    250ms    Named Button Is Enabled    ${window}    Click me when enabled
    Click Named Element    ${window}    button    Click me when enabled
    Click Named Element    ${window}    button    Run job
    Text Should Be Visible    ${window}    queued    timeout=1s
    Text Should Be Visible    ${window}    processing    timeout=3s
    Text Should Be Visible    ${window}    done    timeout=5s
    Text Should Be Visible    ${window}    5/5    timeout=5s
    Save Completion Screenshot    ${window}    dynamic-waits-complete.png

Complete Hover Tooltips And Menus
    ${window}=    Open Playground Page    hover-tooltips    Hover, Tooltips & Menus    HOVER, TOOLTIPS & MENUS
    Reveal Text In Page    ${window}    Ada Chen
    Hover Profile Card    ${window}    Ada Chen
    Text Should Be Visible    ${window}    Follow    timeout=3s
    Click Visible Named Element    ${window}    button    Follow
    Text Should Be Visible    ${window}    You now follow Ada Chen    timeout=3s
    Reveal Text In Page    ${window}    Hover me (JS, 500ms)
    Hover Named Element    ${window}    button    Hover me (JS, 500ms)
    Sleep    700ms
    Reveal Text In Page    ${window}    Products
    Hover Named Element    ${window}    button    Products ▾
    Text Should Be Visible    ${window}    Testing tools    timeout=3s
    Hover Named Element    ${window}    button    Testing tools
    Text Should Be Visible    ${window}    Playwright runner    timeout=3s
    Click Visible Named Element    ${window}    button    Playwright runner
    Text Should Be Visible    ${window}    You chose: Playwright runner    timeout=3s
    Run Javascript In Page    ${window}    ${CONTEXT_MENU_JS}
    Text Should Be Visible    ${window}    Copy    timeout=3s
    Click Named Element    ${window}    menuitem    Copy
    Text Should Be Visible    ${window}    Context action: Copy    timeout=3s
    All Objectives Should Be Done    ${window}    4
    Save Completion Screenshot    ${window}    hover-tooltips-complete.png

Complete Windows And Tabs
    ${window}=    Open Playground Page    windows-tabs    Windows & Tabs    WINDOWS & TABS
    Reveal Text In Page    ${window}    Open popup
    Click Visible Named Element    ${window}    button    Open popup
    ${popup}=    Wait Until Keyword Succeeds    4s    250ms    Get Window    app=${CHROME_APP}    title_contains=Popup |
    Focus Window    ${popup}
    ${popup_state}=    Observe Window    ${popup}    include_screenshot=${True}    include_tree=${True}
    ${code}=    Get Popup Secret Code    ${popup_state}
    Text Should Be Visible    ${popup}    SECRET CODE    timeout=2s
    Click Visible Named Element    ${popup}    button    Close popup
    Focus Window    ${window}
    Text Should Be Visible    ${window}    Popup closed — opener notified    timeout=3s
    Set Named Field    ${window}    textbox    Secret code from the popup    ${code}
    Click Named Element    ${window}    button    Verify code
    Text Should Be Visible    ${window}    Code verified — you read the popup correctly    timeout=3s
    Click Visible Named Element    ${window}    button    Open delayed popup
    ${delayed}=    Wait Until Keyword Succeeds    5s    250ms    Get Window    app=${CHROME_APP}    title_contains=Popup |
    Focus Window    ${delayed}
    Text Should Be Visible    ${delayed}    SECRET CODE    timeout=2s
    Click Visible Named Element    ${delayed}    button    Close popup
    Focus Window    ${window}
    Text Should Be Visible    ${window}    Popup closed — opener notified    timeout=3s
    All Objectives Should Be Done    ${window}    4
    Save Completion Screenshot    ${window}    windows-tabs-complete.png

Complete Infinite Scroll
    ${window}=    Open Playground Page    infinite-scroll    Infinite Scroll    INFINITE SCROLL
    Reveal Text In Page    ${window}    Flaky tests are bugs with better lawyers.
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${first}=    Find Element    ${state}    role=text    name=Flaky tests are bugs with better lawyers.    visible=${True}
    ${point}=    Get Element Center    ${state}    ${first}
    FOR    ${index}    IN RANGE    20
        Scroll    ${window}    dy=300    x=${point.x}    y=${point.y}
        Sleep    950ms
    END
    ${loaded}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    Feed Should Be Fully Loaded    ${loaded}
    Find Element    ${loaded}    role=text    name=Item 35: the needle in the haystack.    visible=${False}
    All Objectives Should Be Done    ${window}    4
    ${end_state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${top}=    Find Element    ${end_state}    role=button    name=↑ Scroll to top    visible=${True}
    Click Element    ${window}    ${top}    delivery=foreground    verify=none
    Sleep    2s
    Text Should Be Visible    ${window}    Flaky tests are bugs with better lawyers.    timeout=3s
    Save Completion Screenshot    ${window}    infinite-scroll-complete.png

Complete File Upload And Download
    ${window}=    Open Playground Page    upload-download    File Upload & Download    FILE UPLOAD & DOWNLOAD
    ${files}=    Create Upload Fixtures    %{ADH_RPA_OUTPUT_DIR}
    Select Files With Picker    ${window}    text    Choose a file    ${files}[single]
    Text Should Be Visible    ${window}    single-upload.txt    timeout=3s
    Select Files With Picker    ${window}    text    Choose a file    ${files}[oversized]
    Text Should Be Visible    ${window}    rejected    timeout=3s
    ${multi_value}=    Build Multi File Dialog Value    ${files}[multi_one]    ${files}[multi_two]    ${files}[multi_three]
    Select Files With Picker    ${window}    text    Choose files    ${multi_value}
    Text Should Be Visible    ${window}    multi-one.txt    timeout=3s
    Text Should Be Visible    ${window}    multi-two.txt    timeout=3s
    Text Should Be Visible    ${window}    multi-three.txt    timeout=3s
    Select Files With Picker    ${window}    button    Upload files by dropping them here or pressing Enter to browse    ${files}[drop_zone]
    Text Should Be Visible    ${window}    drop-zone.txt    timeout=3s
    Reveal Text In Page    ${window}    Generate lastest-report.csv
    Click Visible Named Element    ${window}    button    Generate lastest-report.csv
    All Objectives Should Be Done    ${window}    5
    Save Completion Screenshot    ${window}    file-upload-download-complete.png

*** Keywords ***
Open Playground Page
    [Arguments]    ${route}    ${title_marker}    ${page_marker}
    ${windows}=    List Windows    ${CHROME_APP}
    Should Not Be Empty    ${windows}
    ${window}=    Get Window    app=${CHROME_APP}    title_contains=Lastest
    Focus Window    ${window}
    ${before}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    Text Should Be Visible    ${before}    Playground
    Press Key    ${window}    CTRL+L
    Press Key    ${window}    CTRL+A
    Type Text    ${window}    ${BASE_URL}/${route}    verify=none
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    ${page_marker}    timeout=12s
    ${window}=    Get Window    window=${window}
    Focus Window    ${window}
    Window Title Should Contain    ${window}    ${title_marker}    timeout=5s
    RETURN    ${window}

Click Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Click Element    ${window}    ${element}    verify=none

Click Visible Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${True}
    Click Element    ${window}    ${element}    delivery=foreground    verify=none

Reveal Text In Page
    [Arguments]    ${window}    ${text}
    Press Key    ${window}    CTRL+F
    Type Text    ${window}    ${text}    verify=none
    Press Key    ${window}    ESC

Run Javascript In Page
    [Arguments]    ${window}    ${script}
    Press Key    ${window}    CTRL+L
    Type Text    ${window}    ${script}    verify=none
    Press Key    ${window}    ENTER

Hover Profile Card
    [Arguments]    ${window}    ${profile_name}
    Scroll    ${window}    dy=1
    Sleep    200ms
    ${layout}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${label}=    Find Element    ${state}    role=text    name=${profile_name}    visible=${True}
    ${card}=    Get Unique Ancestor By Class    ${state}    ${label}    group    pg-reveal-card
    ${point}=    Get Element Center    ${state}    ${card}
    Scroll    ${window}    dx=0.01    x=${point.x}    y=${point.y}

Hover Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${True}
    ${point}=    Get Element Center    ${state}    ${element}
    Scroll    ${window}    dx=0.01    x=${point.x}    y=${point.y}

Select Files With Picker
    [Arguments]    ${window}    ${role}    ${name}    ${file_value}
    IF    '${role}' == 'button'
        Reveal Text In Page    ${window}    Drag files here
    ELSE
        Reveal Text In Page    ${window}    ${name}
    END
    ${before}=    List Windows
    Click Visible Named Element    ${window}    ${role}    ${name}
    ${dialog}=    Wait Until Keyword Succeeds    4s    250ms    Get New File Dialog    ${before}
    Focus Window    ${dialog}
    ${dialog_state}=    Observe Window    ${dialog}    include_screenshot=${True}    include_tree=${True}
    ${file_box}=    Find File Name Box    ${dialog_state}
    Set Field Value    ${dialog}    ${file_value}    ${file_box}    verify=none
    Press Key    ${dialog}    ENTER
    Sleep    700ms
    Focus Window    ${window}

Get New File Dialog
    [Arguments]    ${before}
    ${after}=    List Windows
    ${dialog}=    Select New File Dialog    ${before}    ${after}    ${CHROME_APP}
    RETURN    ${dialog}

Set Named Field
    [Arguments]    ${window}    ${role}    ${name}    ${value}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${field}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Set Field Value    ${window}    ${value}    ${field}    verify=none

Set Partial Named Field
    [Arguments]    ${window}    ${role}    ${name_part}    ${value}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${field}=    Find Element    ${state}    role=${role}    name_contains=${name_part}    visible=${False}
    Set Field Value    ${window}    ${value}    ${field}    verify=none

Select First Native Option
    [Arguments]    ${window}    ${name}
    Click Named Element    ${window}    combobox    ${name}
    Press Key    ${window}    HOME
    Press Key    ${window}    DOWN
    Press Key    ${window}    ENTER

Select Three Tools
    [Arguments]    ${window}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}    include_actions=${True}
    ${first}=    Find Element    ${state}    role=listitem    name=Playwright    visible=${False}
    ${second}=    Find Element    ${state}    role=listitem    name=Selenium    visible=${False}
    ${third}=    Find Element    ${state}    role=listitem    name=Cypress    visible=${False}
    Perform Secondary Action    ${window}    ${first}    select    verify=none
    Perform Secondary Action    ${window}    ${second}    select    verify=none
    Perform Secondary Action    ${window}    ${third}    select    verify=none

Add Cafe Product
    [Arguments]    ${window}    ${product}
    Reveal Text In Page    ${window}    Add to cart
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${label}=    Find Element    ${state}    role=text    name=${product}    visible=${False}
    ${name_group}=    Get Unique Ancestor By Class    ${state}    ${label}    group    pg-cafe__name
    ${button}=    Find Following Sibling    ${state}    ${name_group}    button    Add to cart
    ${point}=    Get Element Center    ${state}    ${button}
    Click Observed Point    ${window}    ${state}    ${point.x}    ${point.y}    verify=none

Click Calendar Day
    [Arguments]    ${window}    ${section_name}    ${scroll_marker}    ${day}
    Reveal Text In Page    ${window}    ${scroll_marker}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${heading}=    Find Element    ${state}    role=text    name=${section_name}    class_name=pg-section__title    visible=${False}
    ${section}=    Get Unique Ancestor By Class    ${state}    ${heading}    group    pg-section
    ${button}=    Find Descendant By Name    ${state}    ${section}    button    ${day}
    ${point}=    Get Element Center    ${state}    ${button}
    Click Observed Point    ${window}    ${state}    ${point.x}    ${point.y}    verify=none

Named Button Is Enabled
    [Arguments]    ${window}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    Named Element Should Be Enabled    ${state}    button    ${name}

Stop Progress Near 75
    [Arguments]    ${window}
    ${stopped}=    Set Variable    ${False}
    FOR    ${index}    IN RANGE    30
        ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
        ${stop}=    Find Stop If Progress At Least    ${state}    72
        IF    $stop is not None
            Click Element    ${window}    ${stop}    verify=none
            ${stopped}=    Set Variable    ${True}
            BREAK
        END
        Sleep    100ms
    END
    Should Be True    ${stopped}    Progress did not reach the stop threshold.

Save Completion Screenshot
    [Arguments]    ${window}    ${filename}
    Press Key    ${window}    CTRL+HOME
    ${artifact}=    Capture Screenshot    ${window}
    Save Artifact    ${artifact}    %{ADH_RPA_OUTPUT_DIR}/${filename}

All Objectives Should Be Done
    [Arguments]    ${window}    ${expected}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    Objective Count Should Be Done    ${state}    ${expected}
