# QEMU と UEFI ファームウェアの場所を探し、esp フォルダから起動する。
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Find-FirstExisting {
    param([string[]]$Candidates)
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            return $candidate
        }
    }
    return $null
}

function Find-Qemu {
    if ($env:QEMU) {
        return $env:QEMU
    }

    $fromPath = Get-Command "qemu-system-x86_64.exe" -ErrorAction SilentlyContinue
    if (-not $fromPath) {
        $fromPath = Get-Command "qemu-system-x86_64" -ErrorAction SilentlyContinue
    }
    if ($fromPath) {
        return $fromPath.Source
    }

    $programFiles = ${env:ProgramFiles}
    $programFilesX86 = ${env:ProgramFiles(x86)}
    return Find-FirstExisting @(
        $(if ($programFiles) { Join-Path $programFiles "qemu\qemu-system-x86_64.exe" }),
        $(if ($programFilesX86) { Join-Path $programFilesX86 "qemu\qemu-system-x86_64.exe" })
    )
}

function Find-QemuImg {
    param([string]$QemuPath)

    if ($env:QEMU_IMG) {
        return $env:QEMU_IMG
    }

    $qemuDir = Split-Path -Parent $QemuPath
    $besideQemu = Find-FirstExisting @(
        (Join-Path $qemuDir "qemu-img.exe"),
        (Join-Path $qemuDir "qemu-img")
    )
    if ($besideQemu) {
        return $besideQemu
    }

    $fromPath = Get-Command "qemu-img.exe" -ErrorAction SilentlyContinue
    if (-not $fromPath) {
        $fromPath = Get-Command "qemu-img" -ErrorAction SilentlyContinue
    }
    if ($fromPath) {
        return $fromPath.Source
    }
    return $null
}

function Find-OvmfCode {
    param([string]$QemuPath)

    $qemuDir = Split-Path -Parent $QemuPath
    $shareDir = Join-Path $qemuDir "share"
    return Find-FirstExisting @(
        $env:OVMF_CODE,
        (Join-Path $shareDir "edk2-x86_64-code.fd"),
        (Join-Path $shareDir "OVMF_CODE.fd"),
        (Join-Path $shareDir "OVMF.fd"),
        (Join-Path $qemuDir "edk2-x86_64-code.fd")
    )
}

function Find-OvmfVarsTemplate {
    param(
        [string]$QemuPath,
        [string]$CodePath
    )

    $qemuDir = Split-Path -Parent $QemuPath
    $shareDir = Join-Path $qemuDir "share"
    $codeDir = Split-Path -Parent $CodePath
    $codeName = Split-Path -Leaf $CodePath
    $pairedName = $codeName -replace "CODE", "VARS" -replace "code", "vars"
    $pairedPath = $null
    if ($pairedName -ne $codeName) {
        $pairedPath = Join-Path $codeDir $pairedName
    }

    $found = Find-FirstExisting @(
        $env:OVMF_VARS,
        $pairedPath,
        (Join-Path $shareDir "edk2-i386-vars.fd"),
        (Join-Path $shareDir "edk2-x86_64-vars.fd"),
        (Join-Path $shareDir "OVMF_VARS.fd")
    )
    if ($found) {
        return $found
    }

    if (Test-Path -LiteralPath $shareDir -PathType Container) {
        $extra = Get-ChildItem -LiteralPath $shareDir -Filter "*vars*.fd" -File -ErrorAction SilentlyContinue |
            Where-Object {
                $name = $_.Name
                $isOtherArch = $name -match '(?i)(aarch64|arm64|riscv|loongarch)'
                $isX86 = $name -match '(?i)(i386|x86[_-]?64|x64|OVMF[_-]?VARS)'
                $isX86 -and -not $isOtherArch
            } |
            Select-Object -First 1
        if ($extra) {
            return $extra.FullName
        }
    }
    return $null
}

$qemu = Find-Qemu
if (-not $qemu) {
    Write-Error "qemu-system-x86_64 が見つかりません。QEMU を入れるか、環境変数 QEMU に実行ファイルのパスを入れてください。"
}

$ovmfCode = Find-OvmfCode -QemuPath $qemu
if (-not $ovmfCode) {
    Write-Error "UEFI ファームウェアが見つかりません。QEMU の share フォルダを確認するか、環境変数 OVMF_CODE にファームウェアのパスを入れてください。"
}

$varsFile = Join-Path $root "edk2-vars.fd"
$varsTemplate = Find-OvmfVarsTemplate -QemuPath $qemu -CodePath $ovmfCode
if ($varsTemplate) {
    Copy-Item -LiteralPath $varsTemplate -Destination $varsFile -Force
} else {
    $qemuImg = Find-QemuImg -QemuPath $qemu
    if (-not $qemuImg) {
        Write-Error "変数ファイルの雛形が無く、qemu-img も見つかりません。Windows の QEMU では edk2-i386-vars.fd が同梱されていないことがあります。"
    }
    Write-Host "変数ファイルの雛形が無いので、qemu-img で edk2-vars.fd を作ります。"
    & $qemuImg create -f raw $varsFile 540672 | Out-Null
}

$bootDrive = $null
if (Test-Path -LiteralPath "disk.img") {
    $bootDrive = "format=raw,file=disk.img"
} elseif ((Test-Path -LiteralPath "esp\EFI\BOOT\BOOTX64.EFI") -and (Test-Path -LiteralPath "esp\kernel.elf")) {
    $bootDrive = "format=raw,file=fat:rw:esp"
} else {
    Write-Error "起動ディスクがありません。先に mise run image を実行してください。"
}

$qemuArgs = @(
    "-machine", "q35",
    "-m", "512M",
    "-drive", "if=pflash,format=raw,readonly=on,file=$ovmfCode",
    "-drive", "if=pflash,format=raw,file=$varsFile",
    "-drive", $bootDrive,
    "-device", "qemu-xhci,id=xhci",
    "-device", "usb-mouse,bus=xhci.0",
    "-device", "usb-kbd,bus=xhci.0",
    "-net", "none"
)

if ($env:MY_OS_QEMU_HEADLESS -eq "1") {
    $qemuArgs += @("-display", "none")
}
if ($env:MY_OS_QEMU_MONITOR) {
    $qemuArgs += @("-monitor", $env:MY_OS_QEMU_MONITOR)
}

Write-Host "QEMU: $qemu"
Write-Host "UEFI: $ovmfCode"
& $qemu @qemuArgs @args
exit $LASTEXITCODE
