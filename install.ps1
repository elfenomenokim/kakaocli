# Installs katokbridge for this Windows user into %LOCALAPPDATA%\Programs\katokbridge.
#   irm https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $repo = 'https://github.com/elfenomenokim/katokbridge'
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\katokbridge'

    $version = $env:KATOKBRIDGE_VERSION
    if (-not $version) {
        $version = (Invoke-RestMethod 'https://api.github.com/repos/elfenomenokim/katokbridge/releases/latest').tag_name
    }
    $version = $version.TrimStart('v')
    $name = "katokbridge-$version-windows-x64"
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        Write-Host "Downloading katokbridge $version"
        Invoke-WebRequest "$repo/releases/download/v$version/$name.zip" -OutFile "$tmp\a.zip" -UseBasicParsing
        Invoke-WebRequest "$repo/releases/download/v$version/$name.zip.sha256" -OutFile "$tmp\a.sha256" -UseBasicParsing
        $want = ((Get-Content "$tmp\a.sha256" -Raw).Trim() -split '\s+')[0]
        if ((Get-FileHash "$tmp\a.zip" -Algorithm SHA256).Hash -ne $want) {
            throw 'Checksum does not match; nothing was installed'
        }
        Expand-Archive "$tmp\a.zip" $tmp
        New-Item -ItemType Directory -Force $dir | Out-Null
        # A running program keeps its file locked but lets it be renamed, so an update works while Claude is open.
        Get-ChildItem $dir -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
        foreach ($file in Get-ChildItem "$tmp\$name" -File) {
            $target = Join-Path $dir $file.Name
            if (Test-Path $target) { Move-Item $target "$target.$([Guid]::NewGuid().ToString('N')).old" }
            Copy-Item $file.FullName $target
        }
        Get-ChildItem $dir -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($path -split ';') -notcontains $dir) {
        [Environment]::SetEnvironmentVariable('Path', (@($path, $dir) | Where-Object { $_ }) -join ';', 'User')
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$env:Path;$dir" }
    Write-Host "Installed: $dir\katokbridge.exe"
    & "$dir\katokbridge.exe" --version
}
