*** Settings ***
Library         adh.robot.ADHLibrary    artifact_policy=explicit    default_timeout=${PAGE_TIMEOUT}
Library         Collections
Suite Teardown  Stop ADH Session

*** Variables ***
${BASE_URL}       https://www.baidu.com/
${QUERY}          ADH RPA smoke test
${PAGE_TIMEOUT}   15s
${APP_NAME}       Microsoft Edge

*** Tasks ***
Search Baidu With A Parameterized Query
    Start ADH Session    baidu_search_smoke
    ${apps}=    List Apps
    ${app_candidates}=    Evaluate    [app for app in $apps if app.name == $APP_NAME]
    Length Should Be    ${app_candidates}    1
    ${app}=    Get From List    ${app_candidates}    0
    ${before}=    List Windows    app=${app}
    ${launch_args}=    Create List    --new-window    ${BASE_URL}
    ${launched}=    Open App    ${app}    args=${launch_args}    wait_for_window=${PAGE_TIMEOUT}
    ${after}=    List Windows    app=${app}
    ${new_windows}=    Evaluate
    ...    [window for window in $after if str(window.id) not in {str(item.id) for item in $before}]
    Length Should Be    ${new_windows}    1
    ${window}=    Get From List    ${new_windows}    0
    Focus Window    ${window}
    Window Title Should Contain    ${window}    百度    timeout=${PAGE_TIMEOUT}
    ${search}=    Wait For Element
    ...    ${window}
    ...    role=textbox
    ...    ancestor_role=document
    ...    ancestor_name_contains=百度
    ...    timeout=${PAGE_TIMEOUT}
    Set Field Value    ${window}    ${QUERY}    ${search}    verify=none
    ${button}=    Wait For Element
    ...    ${window}
    ...    role=button
    ...    name=百度一下
    ...    ancestor_role=document
    ...    timeout=${PAGE_TIMEOUT}
    Click Element    ${window}    ${button}    verify=none
    Window Title Should Contain    ${window}    ${QUERY}    timeout=${PAGE_TIMEOUT}
    ${result}=    Text Should Be Visible    ${window}    ${QUERY}    timeout=${PAGE_TIMEOUT}
    ${screenshot}=    Capture Screenshot    ${window}
    Save Artifact    ${screenshot}    %{ADH_RPA_OUTPUT_DIR}${/}final-screenshot.png
    Log    Final screenshot artifact: ${screenshot.id}
