param(
    [Parameter(Mandatory=$true)][string]$Exe,
    [ValidateRange(100,10000)][int]$Count=1000
)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class FluxPerfWin {
 [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
 [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int n);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [StructLayout(LayoutKind.Sequential)] public struct POINT {public int X,Y;}
 [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
 [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h,uint flags);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr extra);
}
'@
$exePath=(Resolve-Path -LiteralPath $Exe).Path
$fixture=Join-Path ([IO.Path]::GetTempPath()) ('FluxPerf-'+[guid]::NewGuid().ToString('N'))
$p=$null
try {
 [void][IO.Directory]::CreateDirectory($fixture)
 for($i=0;$i -lt $Count;$i++){[IO.File]::WriteAllText((Join-Path $fixture ('flux-test-{0:D5}.txt' -f $i)), 'fixture')}
 $p=Start-Process -FilePath $exePath -PassThru
 for($i=0;$i -lt 30;$i++){Start-Sleep -Milliseconds 300;$p.Refresh();if($p.HasExited -or $p.MainWindowHandle -ne 0){break}}
 if($p.HasExited -or $p.MainWindowHandle -eq 0){throw 'No window'}
 $h=$p.MainWindowHandle
 $root=[System.Windows.Automation.AutomationElement]::FromHandle($h)
 function FindName([string]$name){
   $c=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$name)
   $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$c)
 }
 function FindId([string]$id){
   $c=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::AutomationIdProperty,$id)
   $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$c)
 }
 function InvokeButton($control){
   if(!$control){throw 'Button missing'}
   $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
 }
 function WaitName([string]$name,[int]$ms=12000) {
   $timer=[Diagnostics.Stopwatch]::StartNew()
   do {$control=FindName $name;if($control){return $control};Start-Sleep -Milliseconds 150} while($timer.ElapsedMilliseconds -lt $ms)
   throw "Timed out waiting for $name"
 }
 function VisibleNames {
   $elements=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
   @($elements | ForEach-Object {$_.Current.Name} | Where-Object {$_ -match '^flux-test-\d{5}\.txt$'} | Sort-Object -Unique)
 }
 function FindScroller {
   $pane=FindId 'contentPane'
   $pattern=$null
   if($pane -and $pane.TryGetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern,[ref]$pattern) -and $pattern.Current.VerticallyScrollable){return $pattern}
   $all=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
   foreach($el in $all){
     $pattern=$null
     if($el.TryGetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern,[ref]$pattern) -and $pattern.Current.VerticallyScrollable){
       if($el.Current.BoundingRectangle.Width -gt 300){return $pattern}
     }
   }
   return $null
 }
 $null=WaitName 'Maximize'
 $null=WaitName 'Home'
 InvokeButton (FindName 'Maximize')
 Start-Sleep -Milliseconds 600
 if(![FluxPerfWin]::IsZoomed($h)){throw 'Maximize failed'}
 InvokeButton (WaitName 'Restore')
 Start-Sleep -Milliseconds 600
 if([FluxPerfWin]::IsZoomed($h)){throw 'Restore failed'}
 Write-Output 'PASS window maximize / restore'
 $ws=New-Object -ComObject WScript.Shell
 if(!$ws.AppActivate($p.Id)){throw 'Cannot focus test window'}
 [void][FluxPerfWin]::SetForegroundWindow($h)
 Start-Sleep -Milliseconds 200
 if([FluxPerfWin]::GetForegroundWindow() -ne $h){throw 'Test window is not foreground'}
 $refresh=FindId 'btnRefresh'
 $search=FindId 'searchInput'
 if($refresh -and $search){
   $r=$refresh.Current.BoundingRectangle
   $s=$search.Current.BoundingRectangle
   $point=New-Object FluxPerfWin+POINT
   $point.X=[int]($r.Right+($s.Left-$r.Right)*0.68)
   $point.Y=[int]($r.Top+$r.Height/2)
   if([FluxPerfWin]::GetAncestor([FluxPerfWin]::WindowFromPoint($point),2) -ne $h){throw 'Address bar point not in test window'}
   $oldPoint=New-Object FluxPerfWin+POINT
   [void][FluxPerfWin]::GetCursorPos([ref]$oldPoint)
   try {
     [void][FluxPerfWin]::SetCursorPos($point.X,$point.Y)
     [FluxPerfWin]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
     [FluxPerfWin]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
   } finally {[void][FluxPerfWin]::SetCursorPos($oldPoint.X,$oldPoint.Y)}
 }else{
   $ws.SendKeys('^l')
 }
 Start-Sleep -Milliseconds 400
 $address=FindId 'addressInput'
 if(!$address){
   $c=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::HasKeyboardFocusProperty,$true)
   $address=$root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$c)
 }
 if(!$address){throw 'Address input not exposed'}
 $valuePattern=$null
 if($address.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$valuePattern)){
   $address.SetFocus()
   $valuePattern.SetValue($fixture)
 }else{
   if(!$ws.AppActivate($p.Id)){throw 'Test window is not active'}
   Start-Sleep -Milliseconds 200
   $focused=[System.Windows.Automation.AutomationElement]::FocusedElement
   if($focused.Current.ControlType -ne [System.Windows.Automation.ControlType]::Edit){throw "Address input not focused: $($focused.Current.ControlType.ProgrammaticName)"}
   if($fixture -match '[+^%~(){}\[\]]'){throw 'Fixture path contains SendKeys metacharacters'}
   $ws.SendKeys('^a')
   $ws.SendKeys($fixture)
 }
 if([FluxPerfWin]::GetForegroundWindow() -ne $h){throw 'Test window lost focus before navigation'}
 $timer=[Diagnostics.Stopwatch]::StartNew()
 $ws.SendKeys('{ENTER}')
 $null=WaitName "$Count items" 20000
 $timer.Stop()
 $first='flux-test-00000.txt'
 $last='flux-test-{0:D5}.txt' -f ($Count-1)
 $null=WaitName $first
 Write-Output "PASS folder listing: $Count files; status visible after $($timer.ElapsedMilliseconds) ms (includes UIA polling)"
 foreach($mode in @('details','grid','grid-xl')){
   if($mode -ne 'details'){
     $view=FindId 'btnViewMenu'
     if(!$view){$view=FindName 'View'}
     if(!$view){throw 'View menu not exposed'}
     InvokeButton $view
     Start-Sleep -Milliseconds 250
     $label=if($mode -eq 'grid'){'(Grid)'}else{'(Large Icons)'}
     $elements=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
     $button=$elements | Where-Object {$_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and $_.Current.Name.Contains($label)} | Select-Object -First 1
     InvokeButton $button
     Start-Sleep -Milliseconds 350
   }
   $null=WaitName $first
   $names=VisibleNames
   if($names.Count -ge $Count){throw "$mode mounted all $Count entries"}
   $scroll=FindScroller
   if(!$scroll){throw "No scroll pattern for $mode"}
   $scroll.SetScrollPercent(-1,100)
   $null=WaitName $last
   $endNames=VisibleNames
   if($endNames.Count -ge $Count){throw "$mode mounted all entries at bottom"}
   Write-Output "PASS $mode : first=$($names.Count) last=$($endNames.Count) exposed file names; last file reached"
   $scroll=FindScroller
   $scroll.SetScrollPercent(-1,0)
   $null=WaitName $first
 }
 InvokeButton (FindName 'Minimize')
 Start-Sleep -Milliseconds 600
 if(![FluxPerfWin]::IsIconic($h)){throw 'Minimize failed'}
 [void][FluxPerfWin]::ShowWindow($h,9)
 Start-Sleep -Milliseconds 600
 InvokeButton (FindName 'Close')
 if(!$p.WaitForExit(7000)){throw 'Close failed'}
 Write-Output 'PASS minimize / close'
} finally {
 if($p -and !$p.HasExited){
   if($p.MainWindowHandle -ne 0){[void]$p.CloseMainWindow();[void]$p.WaitForExit(3000)}
   if(!$p.HasExited){Write-Warning "Test instance still running: $($p.Id)"}
 }
 if(Test-Path -LiteralPath $fixture){Remove-Item -LiteralPath $fixture -Recurse -Force}
}
