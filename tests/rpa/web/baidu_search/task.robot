*** Settings ***
Library         adh.robot.ADHLibrary    artifact_policy=explicit    default_timeout=${PAGE_TIMEOUT}
Suite Teardown  Stop ADH Session

*** Variables ***
${BASE_URL}       https://www.baidu.com/
${QUERY}          ADH RPA smoke test
${PAGE_TIMEOUT}   15s

*** Tasks ***
Search Baidu With A Parameterized Query
    Start ADH Session    baidu_search_smoke
    ${window}=    Open Web Page    ${BASE_URL}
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
    Save Artifact    ${screenshot}    %{ADH_RPA_OUTPUT_DIR}${/}final-screenshot.bmp
    Log    Final screenshot artifact: ${screenshot.id}
