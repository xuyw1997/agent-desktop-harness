*** Settings ***
Library    adh.robot.library.ADHLibrary
Library    helpers.py

*** Variables ***
${CHROME_APP}    chrome.exe
${BASE_URL}      https://lastest.cloud/playground

*** Tasks ***
Complete Form Fields
    ${window}=    Open Playground Page    forms    Form Fields    FORM FIELDS
    Click Named Element    ${window}    button    Create account
    Text Should Be Visible    ${window}    fields need attention    timeout=5s
    Set Named Field    ${window}    textbox    EMAIL    broken-email
    Click Named Element    ${window}    textbox    FIRST NAME
    Text Should Be Visible    ${window}    valid email    timeout=5s
    Set Named Field    ${window}    textbox    FIRST NAME    Ada
    Set Named Field    ${window}    textbox    LAST NAME    Lovelace
    Set Named Field    ${window}    textbox    EMAIL    ada@example.com
    Type Secret Field    ${window}    PASSWORD    StrongPass12345
    Text Should Be Visible    ${window}    Strong    timeout=5s
    Set Named Field    ${window}    spinner    AGE    36
    Set Named Field    ${window}    textbox    BIO (OPTIONAL)    Automated with ADH Robot Framework
    Choose First Role    ${window}
    Perform Named Secondary    ${window}    checkbox    I accept the terms and conditions    toggle
    Click Named Element    ${window}    button    Create account
    Text Should Be Visible    ${window}    Terms accepted: yes    timeout=8s
    Save Completion Screenshot    ${window}    form-fields-complete.png

Complete Buttons
    ${window}=    Open Playground Page    buttons    Buttons    BUTTONS
    Click Named Element    ${window}    button    Click me
    Double Click Named Element    ${window}    Double-click me
    Focus And Context Activate    ${window}    Right-click me
    Click Named Element    ${window}    button    Catch me
    Dismiss Page Overlay Safely    ${window}
    Click Named Element    ${window}    button    Click me if you can
    Text Should Be Visible    ${window}    Covered button clicked    timeout=5s
    Save Completion Screenshot    ${window}    buttons-complete.png

Complete Checkboxes And Radios
    ${window}=    Open Playground Page    checkboxes-radios    Checkboxes & Radios    CHECKBOXES & RADIOS
    Perform Named Secondary    ${window}    checkbox    Unit tests    toggle
    Text Should Be Visible    ${window}    indeterminate    timeout=5s
    Perform Named Secondary    ${window}    checkbox    Run all test suites    toggle
    Perform Partial Secondary    ${window}    radio    Pro    select
    Perform Named Secondary    ${window}    button    Email notifications    toggle
    Text Should Be Visible    ${window}    Notifications:    timeout=5s
    Save Completion Screenshot    ${window}    checkboxes-radios-complete.png

Complete Login Flow
    ${window}=    Open Playground Page    login    Login Flow    LOGIN FLOW
    Set Named Field    ${window}    textbox    EMAIL    qa@lastest.cloud
    Type Secret Field    ${window}    PASSWORD    wrong-password
    Click Named Element    ${window}    button    Sign in
    Text Should Be Visible    ${window}    Invalid    timeout=5s
    Set Named Field    ${window}    textbox    EMAIL    locked@lastest.cloud
    Type Secret Field    ${window}    PASSWORD    anything
    Click Named Element    ${window}    button    Sign in
    Text Should Be Visible    ${window}    locked    timeout=5s
    Set Named Field    ${window}    textbox    EMAIL    qa@lastest.cloud
    Type Secret Field    ${window}    PASSWORD    SuperSecret123!
    Click Named Element    ${window}    button    Sign in
    Text Should Be Visible    ${window}    Welcome    timeout=8s
    Click Named Element    ${window}    button    Log out
    Text Should Be Visible    ${window}    SIGN IN    timeout=8s
    Save Completion Screenshot    ${window}    login-flow-complete.png

*** Keywords ***
Open Playground Page
    [Arguments]    ${route}    ${title_marker}    ${page_marker}
    ${windows}=    List Windows    ${CHROME_APP}
    Should Not Be Empty    ${windows}
    ${window}=    Get Window    app=${CHROME_APP}    title_contains=Lastest Playground
    Focus Window    ${window}
    ${before}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    Text Should Be Visible    ${before}    Playground
    Window Title Should Contain    ${window}    Lastest Playground    timeout=3s
    Press Key    ${window}    CTRL+L
    Type Text    ${window}    ${BASE_URL}/${route}
    Press Key    ${window}    ENTER
    Text Should Be Visible    ${window}    ${page_marker}    timeout=10s
    ${window}=    Get Window    window=${window}
    Focus Window    ${window}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    Window Title Should Contain    ${window}    ${title_marker}    timeout=3s
    Text Should Be Visible    ${state}    ${page_marker}
    Press Key    ${window}    CTRL+HOME
    RETURN    ${window}

Click Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Click Element    ${window}    ${element}

Click Visible Named Element
    [Arguments]    ${window}    ${role}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${True}
    Click Element    ${window}    ${element}    delivery=foreground

Click Partial Named Element
    [Arguments]    ${window}    ${role}    ${name_part}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=${role}    name_contains=${name_part}    visible=${False}
    Click Element    ${window}    ${element}
Perform Named Secondary
    [Arguments]    ${window}    ${role}    ${name}    ${action}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}    include_actions=${True}
    ${element}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Perform Secondary Action    ${window}    ${element}    ${action}    verify=none

Perform Partial Secondary
    [Arguments]    ${window}    ${role}    ${name_part}    ${action}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}    include_actions=${True}
    ${element}=    Find Element    ${state}    role=${role}    name_contains=${name_part}    visible=${False}
    Perform Secondary Action    ${window}    ${element}    ${action}    verify=none


Double Click Named Element
    [Arguments]    ${window}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=button    name=${name}    visible=${False}
    Double Click Element    ${window}    ${element}

Focus And Context Activate
    [Arguments]    ${window}    ${name}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${element}=    Find Element    ${state}    role=button    name=${name}    visible=${False}
    Click Element    ${window}    ${element}
    Press Key    ${window}    SHIFT+F10

Set Named Field
    [Arguments]    ${window}    ${role}    ${name}    ${value}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${field}=    Find Element    ${state}    role=${role}    name=${name}    visible=${False}
    Set Field Value    ${window}    ${value}    ${field}    verify=none
Type Secret Field
    [Arguments]    ${window}    ${name}    ${value}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${field}=    Find Element    ${state}    role=textbox    name=${name}    visible=${False}
    Click Element    ${window}    ${field}
    Press Key    ${window}    CTRL+A
    Type Text    ${window}    ${value}    verify=none


Choose First Role
    [Arguments]    ${window}
    ${state}=    Observe Window    ${window}    include_screenshot=${False}    include_tree=${True}
    ${role}=    Find Element    ${state}    role=combobox    name=ROLE    visible=${False}
    Click Element    ${window}    ${role}
    Press Key    ${window}    HOME
    Press Key    ${window}    DOWN
    Press Key    ${window}    ENTER

Dismiss Page Overlay Safely
    [Arguments]    ${window}
    Click Named Element    ${window}    button    Reset
    ${state}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    ${dismiss}=    Find Element    ${state}    role=button    name=Dismiss overlay    visible=${False}
    Click Element    ${window}    ${dismiss}    delivery=foreground
    ${after}=    Observe Window    ${window}    include_screenshot=${True}    include_tree=${True}
    Named Element Count Should Be    ${after}    button    Dismiss overlay    1
    Window Title Should Contain    ${window}    Buttons    timeout=3s

Save Completion Screenshot
    [Arguments]    ${window}    ${filename}
    ${artifact}=    Capture Screenshot    ${window}
    Save Artifact    ${artifact}    %{ADH_RPA_OUTPUT_DIR}/${filename}
