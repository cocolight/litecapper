# scripts/dev-sign.ps1 — 本机自动化测试用自签名与信任设置（仅 Windows）
#
# 消除「打开文件 - 安全警告 / 无法验证发布者」：用自签名代码签名证书给
# cargo 产出的 exe 签名，把公钥导入本机受信任根与受信任发布者，并清除 MOTW。
# 私钥只留在当前用户证书存储，不导出 .pfx；不用于对外分发。
[CmdletBinding()]
param(
    [string]$ExePath = "target\debug\litecapper.exe",
    [bool]$InstallTrust = $true,
    [bool]$Unblock = $true,
    [ValidateSet("Default", "Off")][string]$SmartScreenPolicy = "Default",
    [switch]$ForceNewCert,
    [switch]$MachineScope
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$Subject = "CN=litecapper Local Test Signer"
$CodeSigningEku = "1.3.6.1.5.5.7.3.3"

function Assert-Windows {
    if ($env:OS -ne "Windows_NT") { throw "此脚本仅支持 Windows。" }
}

function Test-IsAdmin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    return (New-Object Security.Principal.WindowsPrincipal($id)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Get-TargetExe {
    if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        throw "找不到 exe：$ExePath（先运行 cargo build）"
    }
    $resolved = (Resolve-Path -LiteralPath $ExePath).Path
    if ([IO.Path]::GetExtension($resolved) -ne ".exe") { throw "目标不是 exe：$resolved" }
    return $resolved
}

function Get-SignerCert {
    if (-not $ForceNewCert) {
        $now = Get-Date
        $existing = @(Get-ChildItem "Cert:\CurrentUser\My" | Where-Object {
            $_.Subject -eq $Subject -and
            $_.NotAfter -gt $now -and
            $_.EnhancedKeyUsageList.ObjectId -contains $CodeSigningEku
        } | Sort-Object NotAfter -Descending)
        if ($existing.Count -gt 0) {
            Write-Host "复用已有测试签名证书：$($existing[0].Thumbprint)"
            return $existing[0]
        }
    }
    Write-Host "生成新的自签名代码签名证书：$Subject"
    return New-SelfSignedCertificate -Type CodeSigningCert `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -Subject $Subject `
        -KeyUsage DigitalSignature `
        -KeyLength 2048 `
        -HashAlgorithm SHA256 `
        -NotAfter (Get-Date).AddYears(2)
}

function Install-LocalTrust {
    param([Parameter(Mandatory)][System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    if ($MachineScope) {
        if (-not (Test-IsAdmin)) {
            throw "导入 LocalMachine 证书存储需要管理员权限；去掉 -MachineScope 即可在当前用户范围完成本机签名。"
        }
        $rootStore = "Cert:\LocalMachine\Root"
        $publisherStore = "Cert:\LocalMachine\TrustedPublisher"
    } else {
        $rootStore = "Cert:\CurrentUser\Root"
        $publisherStore = "Cert:\CurrentUser\TrustedPublisher"
    }

    $cer = Join-Path ([IO.Path]::GetTempPath()) ("litecapper-local-signer-{0}.cer" -f [guid]::NewGuid().ToString("N"))
    try {
        Export-Certificate -Cert $Cert -FilePath $cer -Type CERT | Out-Null
        foreach ($store in @($rootStore, $publisherStore)) {
            $known = @(Get-ChildItem $store | Where-Object { $_.Thumbprint -eq $Cert.Thumbprint })
            if ($known.Count -eq 0) {
                Import-Certificate -FilePath $cer -CertStoreLocation $store | Out-Null
                Write-Host "已导入信任存储：$store"
            } else {
                Write-Host "信任存储已包含该证书：$store"
            }
        }
    } finally {
        if (Test-Path -LiteralPath $cer) { Remove-Item -LiteralPath $cer -Force }
    }
}

function Find-Signtool {
    $kits = "C:\Program Files (x86)\Windows Kits\10\bin"
    if (-not (Test-Path -LiteralPath $kits)) { return $null }
    $found = @(Get-ChildItem -Path $kits -Filter "signtool.exe" -Recurse -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Directory.Name -eq "x64" } |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending)
    if ($found.Count -gt 0) { return $found[0].FullName }
    return $null
}

function Sign-Exe {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert,
        [string]$Signtool
    )
    if ($Signtool) {
        & $Signtool sign /fd SHA256 /sha1 $Cert.Thumbprint $Path
        if ($LASTEXITCODE -ne 0) { throw "signtool 签名失败，退出码 $LASTEXITCODE" }
        Write-Host "已用 signtool 签名：$Path"
    } else {
        $result = Set-AuthenticodeSignature -FilePath $Path -Certificate $Cert -HashAlgorithm SHA256
        if ($result.Status -ne "Valid") { throw "Set-AuthenticodeSignature 失败：$($result.Status) $($result.StatusMessage)" }
        Write-Host "已用 Set-AuthenticodeSignature 签名：$Path"
    }
}

function Clear-Motw {
    param([Parameter(Mandatory)][string]$Path)
    $stream = Get-Item -LiteralPath $Path -Stream "Zone.Identifier" -ErrorAction SilentlyContinue
    if ($stream) {
        Unblock-File -LiteralPath $Path
        Write-Host "已清除来源标记 Zone.Identifier"
    }
    if (Get-Item -LiteralPath $Path -Stream "Zone.Identifier" -ErrorAction SilentlyContinue) {
        throw "清除 Zone.Identifier 失败：$Path"
    }
}

function Set-SmartScreen {
    if (-not (Test-IsAdmin)) { throw "修改 SmartScreen 组策略需要管理员权限。" }
    $key = "HKLM:\SOFTWARE\Policies\Microsoft\Windows\System"
    if ($SmartScreenPolicy -eq "Off") {
        New-Item -Path $key -Force | Out-Null
        New-ItemProperty -Path $key -Name "EnableSmartScreen" -Value 0 -PropertyType DWord -Force | Out-Null
        Write-Host "已关闭本机 SmartScreen（EnableSmartScreen=0）；恢复命令：Remove-ItemProperty -Path '$key' -Name EnableSmartScreen"
    } else {
        $prop = Get-ItemProperty -Path $key -Name "EnableSmartScreen" -ErrorAction SilentlyContinue
        if ($null -ne $prop -and $prop.EnableSmartScreen -eq 0) {
            Remove-ItemProperty -Path $key -Name "EnableSmartScreen"
            Write-Host "已恢复 SmartScreen 默认策略"
        } else {
            Write-Host "SmartScreen 策略未由本脚本关闭，保持原样"
        }
    }
}

function Assert-Signature {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string]$Signtool
    )
    if ($Signtool) {
        & $Signtool verify /pa /v $Path | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "signtool verify /pa 失败，退出码 $LASTEXITCODE；请检查证书信任范围（必要时加 -MachineScope 并以管理员运行）" }
    } else {
        $sig = Get-AuthenticodeSignature -FilePath $Path
        if ($sig.Status -ne "Valid") { throw "签名验证失败：$($sig.Status) $($sig.StatusMessage)" }
    }
    Write-Host "签名验证通过（本机信任）"
}

Assert-Windows
$Exe = Get-TargetExe
$Signtool = Find-Signtool
$Cert = Get-SignerCert
if ($InstallTrust) { Install-LocalTrust -Cert $Cert }
Sign-Exe -Path $Exe -Cert $Cert -Signtool $Signtool
if ($Unblock) { Clear-Motw -Path $Exe }
if ($SmartScreenPolicy -ne "Default") { Set-SmartScreen }
Assert-Signature -Path $Exe -Signtool $Signtool
Write-Host "完成：$Exe（证书 $($Cert.Thumbprint)，仅本机测试用）"
