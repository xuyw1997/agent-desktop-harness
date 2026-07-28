Get-Process -Name explorer,LogonUI -ErrorAction SilentlyContinue |
    Select-Object ProcessName,SessionId |
    Format-Table -AutoSize

Get-CimInstance Win32_ComputerSystem |
    Select-Object UserName |
    Format-Table -AutoSize
