# Run as Administrator if Windows Defender Firewall blocks phone connections
New-NetFirewallRule -DisplayName "CmdLink Host TCP 9876" -Direction Inbound -Protocol TCP -LocalPort 9876 -Profile Any -Action Allow -ErrorAction SilentlyContinue | Out-Null
New-NetFirewallRule -DisplayName "CmdLink Discovery UDP 9877" -Direction Inbound -Protocol UDP -LocalPort 9877 -Profile Any -Action Allow -ErrorAction SilentlyContinue | Out-Null
Write-Host "Firewall rules added for CmdLink (TCP 9876, UDP 9877 on all profiles)."
