# Inspect the final MSI, including the dialog sequences contributed by WiX extensions.
param([Parameter(Mandatory)][string] $Path)
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $installer.OpenDatabase((Resolve-Path -LiteralPath $Path).Path, 0)

function Get-SetupRows {
    param([string] $Query)
    $view = $database.OpenView($Query)
    try {
        [void]$view.Execute()
        while ($row = $view.Fetch()) {
            $row
        }
    } finally { [void]$view.Close() }
}

$sequence = @{}
foreach ($row in Get-SetupRows 'SELECT `Action`, `Sequence`, `Condition` FROM `InstallUISequence`') {
    $action = $row.StringData(1)
    if ($row.StringData(3) -eq '0') { continue }
    $sequence[$action] = $row.IntegerData(2)
}
$previous = 0
foreach ($action in 'CostFinalize','SetupStart','ResumeDlg','SetupManage','SetupProgress','ExecuteAction') {
    if ($sequence[$action] -le $previous) { throw "Missing or misplaced installer action: $action" }
    $previous = $sequence[$action]
}
if ($sequence.ContainsKey('WelcomeEulaDlg') -or $sequence.ContainsKey('ProgressDlg') -or $sequence['SetupDone'] -ne -1) {
    throw 'Unexpected Windows setup wizard sequence.'
}

$terms = Get-SetupRows "SELECT ``Text`` FROM ``Control`` WHERE ``Dialog_``='LicenseDetails' AND ``Type``='ScrollableText'"
if (!$terms -or $terms.StringData(1) -notmatch 'MIT License') { throw 'License text missing from setup.' }
$open = Get-SetupRows "SELECT ``Dialog_`` FROM ``ControlEvent`` WHERE ``Event``='DoAction' AND ``Argument``='OpenSettings'"
if (!$open -or $open.StringData(1) -ne 'SetupDone') { throw 'Unexpected launch action.' }
foreach ($row in Get-SetupRows 'SELECT `Action` FROM `InstallExecuteSequence`') {
    if ($row.StringData(1) -eq 'OpenSettings') { throw 'Silent setup must never launch the application.' }
}
Write-Output 'Verified setup navigation, license text and interactive-only launch action.'
