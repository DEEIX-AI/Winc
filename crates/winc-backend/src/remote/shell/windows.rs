//! Windows 远端主机的 PowerShell 启动器、公共辅助函数及文件/命令脚本。
//!
//! Windows 远端主机默认以 cmd 或 PowerShell 作为登录 shell（没有 `sh`），所有脚本通过 UTF-16LE Base64
//! 的 `-EncodedCommand` 启动 [`PS_BOOTSTRAP`]，从标准输入读取脚本长度与内容后执行，并将标准输出/错误
//! 直接写入原始字节流（避免 PowerShell 文本编码转换和 CRLF 改写）。

/// 把 `bytes` 编码为标准 Base64（PowerShell 的 `-EncodedCommand` 及参数传递使用）。
pub(super) fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(ALPHABET[((group >> (18 - 6 * i)) & 0x3f) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// 将 PowerShell 脚本文本编码为 `-EncodedCommand` 所需的 UTF-16LE Base64 字符串。
pub(super) fn encode_ps(script: &str) -> String {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64_encode(&utf16)
}

/// PowerShell 单次命令启动器：从标准输入读取十进制长度行与对应字节数的 UTF-8 脚本并执行，
/// 其余标准输入字节留给脚本经 `$global:MI` 读取。
pub(super) const PS_BOOTSTRAP: &str = concat!(
    "$ProgressPreference='SilentlyContinue';$ErrorActionPreference='Stop';",
    "$i=[Console]::OpenStandardInput();$n=0;",
    "while($true){$c=$i.ReadByte();if($c -lt 0){exit 1};if($c -eq 10){break};$n=$n*10+$c-48};",
    "$b=New-Object byte[] $n;$o=0;while($o -lt $n){$r=$i.Read($b,$o,$n-$o);if($r -le 0){exit 1};$o+=$r};",
    "$global:MI=$i;try{$null=. ([ScriptBlock]::Create([Text.Encoding]::UTF8.GetString($b)))}",
    "catch{$e=[Text.Encoding]::UTF8.GetBytes($_.Exception.Message+[char]10);$s=[Console]::OpenStandardError();$s.Write($e,0,$e.Length);exit 1};exit 0",
);

/// 返回通过 `ssh` 在 Windows 远端运行 [`PS_BOOTSTRAP`] 的命令行字符串。
pub(super) fn ps_launcher() -> String {
    format!(
        "powershell -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
        encode_ps(PS_BOOTSTRAP)
    )
}

/// 所有 Windows 远端脚本共用的 PowerShell 前导函数：
/// - `W` / `Fail`：原始 UTF-8 字节写 stdout/stderr
/// - `N` / `P`：协议路径（`/C:/...`、`/UNC/...`）与 Windows 路径互转
/// - `St`：输出 `size secs.nanos mode_hex 0 1 0 0|key`
/// - `Ls`：NUL 分隔列出目录项（`d`/`f`/`l`）
/// - `CopyN` / `RmTree`
pub(super) const PS_PREAMBLE: &str = r#"$ProgressPreference='SilentlyContinue'
$MO=[Console]::OpenStandardOutput()
$ME=[Console]::OpenStandardError()
$U8=New-Object Text.UTF8Encoding $false
$Z=[string][char]0
$NL=[string][char]10
$Sep=[IO.Path]::DirectorySeparatorChar
function W([string]$s){$x=$U8.GetBytes($s);$MO.Write($x,0,$x.Length)}
function Fail([string]$m,[int]$c=1){$MO.Flush();$x=$U8.GetBytes($m+$NL);$ME.Write($x,0,$x.Length);exit $c}
function D([string]$s){$U8.GetString([Convert]::FromBase64String($s))}
function N([string]$p){
if($p -match '^/UNC/([^/]+)/([^/]+)(/.*)?$'){return '\\'+$Matches[1]+'\'+$Matches[2]+($Matches[3] -replace '/','\')}
if($p -match '^/[A-Za-z]:(/|$)'){$p=$p.Substring(1)};if($p -match '^[A-Za-z]:$'){$p+='/'};$p.Replace([char]47,$Sep)}
function P([string]$p){$p=$p.Replace([char]92,[char]47);if($p.StartsWith('//')){$p='/UNC/'+$p.Substring(2)}elseif(-not $p.StartsWith('/')){$p='/'+$p};$p}
function Ex([string]$p){[IO.File]::Exists($p) -or [IO.Directory]::Exists($p)}
function St([string]$k,[bool]$follow=$true){
if($k -eq '/'){return "0 0.0 416d 0 1 0 0|/$NL"}
$p=N $k
try{$i=Get-Item -LiteralPath $p -Force -ErrorAction Stop}catch{return ''}
$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
if($l -and $follow -and $i.Target){
try{$t=Get-Item -LiteralPath $p -ErrorAction Stop;$i=$t;$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0}catch{return ''}
}
$t=$i.LastWriteTimeUtc.Ticks-621355968000000000;$s=[long][Math]::Floor($t/10000000);$f=[long]($t%10000000)
if($f -lt 0){$f+=10000000;$s-=1}
if($l){$m=0xa1ff;$z=0}elseif($i.PSIsContainer){$m=0x41ed;$z=0}else{$m=0x81a4;$z=$i.Length;if($i.Attributes -band [IO.FileAttributes]::ReadOnly){$m=0x8124}}
return ('{0} {1}.{2} {3:x} 0 1 0 0|{4}' -f $z,$s,($f*100).ToString('D9'),$m,$k)+$NL}
function CopyN($from,$to,[long]$n){$buf=New-Object byte[] 65536
while($n -ne 0){$want=65536;if($n -gt 0 -and $n -lt $want){$want=[int]$n};$r=$from.Read($buf,0,$want);if($r -le 0){break};$to.Write($buf,0,$r);if($n -gt 0){$n-=$r}}}
function RmTree([string]$d){foreach($i in @(Get-ChildItem -LiteralPath $d -Force)){$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
if($i.PSIsContainer -and -not $l){RmTree $i.FullName}elseif($i.PSIsContainer){[IO.Directory]::Delete($i.FullName)}else{$i.Attributes='Normal';[IO.File]::Delete($i.FullName)}}
[IO.Directory]::Delete($d)}
function Ls([string]$k){
if($k -eq '/'){foreach($d in [IO.DriveInfo]::GetDrives()){if($d.IsReady){W ('d '+$d.Name.Substring(0,2)+$Z)}};return}
$p=N $k
if(-not [IO.Directory]::Exists($p)){if([IO.File]::Exists($p)){Fail ($k+': not a directory') 2}else{Fail ($k+': No such file or directory') 3}}
try{$e=@(Get-ChildItem -LiteralPath $p -Force -ErrorAction Stop)}catch{Fail ($k+': permission denied') 4}
foreach($i in $e){
$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
if($l){$c='l'}elseif($i.PSIsContainer){$c='d'}else{$c='f'}
W ($c+' '+$i.Name+$Z)}}
"#;

/// 把 `script` 和 Base64 编码的参数 `$A` 拼成一条可交给 PowerShell 启动器的完整脚本。
pub(super) fn ps_script(script: &str, args: &[&[u8]]) -> String {
    let mut out = String::from(PS_PREAMBLE);
    out.push_str("$A=@(");
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("(D '");
        out.push_str(&base64_encode(arg));
        out.push_str("')");
    }
    out.push_str(")\n");
    out.push_str(script);
    out
}

/// 探测 Windows 主机信息与可用工具。
pub(super) const PS_PROBE: &str = r#"W ((P $HOME)+$NL+'Windows'+$NL)
foreach($t in 'git','rg'){if(Get-Command $t -CommandType Application -ErrorAction SilentlyContinue){W ('have:'+$t+$NL)}}
"#;

/// `$A[0]` 为 `'1'` 时跟随链接，`'0'` 时不跟随；`$A[1..]` 为待查询路径。
pub(super) const PS_STAT: &str = r#"$follow=($A[0] -eq '1')
for($j=1;$j -lt $A.Count;$j++){W (St $A[$j] $follow)}
"#;

/// 列出单个目录 `$A[0]`。
pub(super) const PS_READ_DIR: &str = r#"Ls $A[0]
"#;

/// 打开文件 `$A[0]`，先输出 `St` 行、再输出长度标识行和至多 `$A[1]` 字节的内容。
pub(super) const PS_OPEN: &str = r#"$k=$A[0];$len=[long]$A[1]
$st=St $k $true
if($st -eq ''){Fail ($k+': No such file or directory') 3}
W $st
$p=N $k
if([IO.Directory]::Exists($p)){W ('!DIR'+$NL);exit 0}
try{$f=[IO.File]::Open($p,'Open','Read','ReadWrite')}catch{Fail ($_.Exception.Message) 1}
try{W ('!DATA'+$NL);CopyN $f $MO ($len+1)}finally{$f.Close()}
"#;

/// 读取文件 `$A[0]` 从偏移 `$A[1]` 起至多 `$A[2]+1` 字节。
pub(super) const PS_READ_RANGE: &str = r#"$k=$A[0];$off=[long]$A[1];$len=[long]$A[2];$p=N $k
if([IO.Directory]::Exists($p)){Fail ($k+': is a directory') 5}
if(-not [IO.File]::Exists($p)){Fail ($k+': No such file or directory') 3}
$f=[IO.File]::Open($p,'Open','Read','ReadWrite')
try{if($off -gt 0){$null=$f.Seek($off,[IO.SeekOrigin]::Begin)};CopyN $f $MO ($len+1)}finally{$f.Close()}
"#;

/// 读取符号链接 `$A[0]` 的目标。
pub(super) const PS_READ_LINK: &str = r#"$k=$A[0];$p=N $k
try{$i=Get-Item -LiteralPath $p -Force -ErrorAction Stop}catch{Fail ($k+': No such file or directory') 3}
if(-not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -or -not $i.Target){Fail ($k+': invalid argument') 6}
$t=[string]$i.Target
if($t -match '^[A-Za-z]:[/\\]' -or $t.StartsWith('\\')){$t=P $t}else{$t=$t.Replace([char]92,[char]47)}
W $t
"#;

/// 创建目录 `$A[0]`；`$A[1]` 为 `'1'` 时递归创建。
pub(super) const PS_MKDIR: &str = r#"$p=N $A[0];$all=($A[1] -eq '1')
if(-not $all){
if(Ex $p){Fail ($A[0]+': file exists') 7}
$par=[IO.Path]::GetDirectoryName($p)
if($par -and -not [IO.Directory]::Exists($par)){Fail ($A[0]+': No such file or directory') 3}
}
$null=[IO.Directory]::CreateDirectory($p)
"#;

/// 新建文件 `$A[0]` 并写入全部标准输入。
pub(super) const PS_CREATE_NEW: &str = r#"$p=N $A[0]
if(Ex $p){Fail ($A[0]+': file exists') 7}
$f=[IO.File]::Open($p,'CreateNew')
try{$MI.CopyTo($f)}catch{$f.Close();[IO.File]::Delete($p);throw}
$f.Close()
"#;

/// 覆盖写入文件 `$A[0]`。
pub(super) const PS_WRITE: &str = r#"$p=N $A[0]
$f=[IO.File]::Open($p,'Create','Write')
try{$MI.CopyTo($f)}finally{$f.Close()}
"#;

/// 将 `$A[0]` 改名为 `$A[1]`。
pub(super) const PS_RENAME: &str = r#"$from=N $A[0];$to=N $A[1]
if(-not (Ex $from)){Fail ($A[0]+': No such file or directory') 3}
if([IO.Directory]::Exists($from)){[IO.Directory]::Move($from,$to)}else{[IO.File]::Move($from,$to)}
"#;

/// 复制文件 `$A[0]` 到 `$A[1]` 并输出字节数。
pub(super) const PS_COPY: &str = r#"$from=N $A[0];$to=N $A[1]
if(-not [IO.File]::Exists($from)){Fail ($A[0]+': No such file or directory') 3}
[IO.File]::Copy($from,$to,$true)
W ([string](New-Object IO.FileInfo $to).Length)
"#;

/// 复制符号链接 `$A[0]` 为指向同一目标的 `$A[1]`。
pub(super) const PS_COPY_SYMLINK: &str = r#"$from=N $A[0];$to=N $A[1]
$i=Get-Item -LiteralPath $from -Force -ErrorAction Stop
if(-not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -or -not $i.Target){Fail ($A[0]+': invalid argument') 6}
$t=[string]$i.Target
$null=New-Item -ItemType SymbolicLink -Path $to -Target $t -ErrorAction Stop
"#;

/// 创建指向 `$A[0]` 的符号链接 `$A[1]`。
pub(super) const PS_SYMLINK: &str = r#"$t=$A[0];$link=N $A[1]
if($t -match '^/[A-Za-z]:(/|$)' -or $t.StartsWith('/UNC/')){$t=N $t}
$null=New-Item -ItemType SymbolicLink -Path $link -Target $t -ErrorAction Stop
"#;

/// 删除文件或符号链接 `$A[0]`。
pub(super) const PS_REMOVE_FILE: &str = r#"$p=N $A[0]
try{$i=Get-Item -LiteralPath $p -Force -ErrorAction Stop}catch{Fail ($A[0]+': No such file or directory') 3}
$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
if($i.PSIsContainer -and -not $l){Fail ($A[0]+': is a directory') 5}
if($i.PSIsContainer){[IO.Directory]::Delete($p)}else{[IO.File]::Delete($p)}
"#;

/// 删除 `$A[0]`（文件、符号链接或递归目录）。
pub(super) const PS_REMOVE_ALL: &str = r#"$p=N $A[0]
try{$i=Get-Item -LiteralPath $p -Force -ErrorAction Stop}catch{Fail ($A[0]+': No such file or directory') 3}
$l=($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
if($i.PSIsContainer -and -not $l){RmTree $p}elseif($i.PSIsContainer){[IO.Directory]::Delete($p)}else{$i.Attributes='Normal';[IO.File]::Delete($p)}
"#;

/// 原子保存：`$A[0]` 路径、`$A[1]` 期望字节数。只读时以退出码 10 退出；成功后输出新 `St` 行。
pub(super) const PS_SAVE: &str = r#"$k=$A[0];$expected=[long]$A[1];$p=N $k
try{$i=Get-Item -LiteralPath $p -Force -ErrorAction Stop
if(($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $i.Target){
$t=Get-Item -LiteralPath $p -ErrorAction SilentlyContinue;if($t){$p=$t.FullName;$i=$t}
}
if(-not $i.PSIsContainer -and ($i.Attributes -band [IO.FileAttributes]::ReadOnly)){exit 10}
}catch{}
$dir=[IO.Path]::GetDirectoryName($p)
if($dir -and -not [IO.Directory]::Exists($dir)){$null=[IO.Directory]::CreateDirectory($dir)}
$t=[IO.Path]::Combine($dir,'.winc-tmp.'+[Guid]::NewGuid().ToString('N').Substring(0,8))
try{
$o=[IO.File]::Create($t);try{$MI.CopyTo($o)}finally{$o.Close()}
if((New-Object IO.FileInfo $t).Length -ne $expected){Fail 'short write' 1}
if([IO.File]::Exists($p)){
$orig=[IO.File]::Open($p,'Open','Write','Read');try{$orig.SetLength(0);$s=[IO.File]::OpenRead($t);try{$s.CopyTo($orig)}finally{$s.Close()}}finally{$orig.Close()}
[IO.File]::Delete($t)
}else{[IO.File]::Move($t,$p)}
}finally{if([IO.File]::Exists($t)){[IO.File]::Delete($t)}}
W (St $k $true)
"#;

/// 在 Windows 远端运行命令：`$A[0]` 工作目录，`$A[1]` 程序，`$A[2]` 命令行参数，`$A[3..]` `NAME=VALUE` 环境变量。
pub(super) const PS_EXEC: &str = r#"$p=N $A[0]
if($A[0] -ne '' -and $A[0] -ne '/'){
if(-not [IO.Directory]::Exists($p)){Fail ($A[0]+': No such file or directory') 3}
[Environment]::CurrentDirectory=$p
}else{$p=$HOME}
for($j=3;$j -lt $A.Count;$j++){$kv=$A[$j];$x=$kv.IndexOf('=');if($x -gt 0){[Environment]::SetEnvironmentVariable($kv.Substring(0,$x),$kv.Substring($x+1))}}
$exe=$A[1]
if(-not ($exe.Contains('/') -or $exe.Contains([string][char]92))){
$c=Get-Command $exe -CommandType Application -ErrorAction SilentlyContinue|Select-Object -First 1
if($c -eq $null){Fail ($exe+': command not found') 127};$exe=$c.Path
}else{$exe=N $exe}
$si=New-Object Diagnostics.ProcessStartInfo
if($exe -match '[.](cmd|bat)$'){$si.FileName=$env:ComSpec;$si.Arguments='/d /s /c "'+[char]34+$exe+[char]34+' '+$A[2]+'"'}else{$si.FileName=$exe;$si.Arguments=$A[2]}
$si.UseShellExecute=$false;$si.WorkingDirectory=$p
$pr=[Diagnostics.Process]::Start($si);$pr.WaitForExit();exit $pr.ExitCode
"#;

/// Windows 客户端池使用的 PowerShell 帧服务端脚本（仅 Windows 客户端使用，仍可在所有平台编译）。
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) const PS_FRAME_SERVER: &str = r#"$exe=(Get-Process -Id $PID).Path
$ib=New-Object byte[] 65536;$script:ip=0;$script:il=0
function NB{if($script:ip -ge $script:il){$script:il=$MI.Read($ib,0,$ib.Length);$script:ip=0;if($script:il -le 0){exit 0}};$b=$ib[$script:ip];$script:ip++;return $b}
function Hdr{$sb=New-Object Text.StringBuilder;while($true){$c=NB;if($c -eq 10){break};$null=$sb.Append([char]$c)};$sb.ToString().TrimEnd([char]13)}
function Frame([string]$k,[byte[]]$b,[int]$n){W ($k+' '+$n+$NL);if($n -gt 0){$MO.Write($b,0,$n)};$MO.Flush()}
while($true){$h=Hdr;$k=$h.Substring(0,1);$n=[int]$h.Substring(2);if($k -ne 'C'){exit 1}
$sc=New-Object byte[] $n;for($j=0;$j -lt $n;$j++){$sc[$j]=NB}
$si=New-Object Diagnostics.ProcessStartInfo $exe
$si.Arguments=$BOOT;$si.UseShellExecute=$false;$si.CreateNoWindow=$true
$si.RedirectStandardInput=$true;$si.RedirectStandardOutput=$true;$si.RedirectStandardError=$true
$p=[Diagnostics.Process]::Start($si);$cin=$p.StandardInput.BaseStream
$hd=$U8.GetBytes([string]$n+$NL);$cin.Write($hd,0,$hd.Length);$cin.Write($sc,0,$n);$cin.Flush()
$ob=New-Object byte[] 32768;$eb=New-Object byte[] 32768
$ot=$p.StandardOutput.BaseStream.ReadAsync($ob,0,$ob.Length);$et=$p.StandardError.BaseStream.ReadAsync($eb,0,$eb.Length)
$rt=$null;$wt=$null;$ended=$false;$drop=$false;$need=-1;$closed=$false
while($ot -ne $null -or $et -ne $null -or -not $ended -or $wt -ne $null){
if($wt -eq $null -and -not $ended -and $rt -eq $null){
if($script:ip -lt $script:il){
if($need -lt 0){$ih=Hdr;$ik=$ih.Substring(0,1);$need=[int]$ih.Substring(2)
if($ik -eq 'E'){$ended=$true;$need=-1;if(-not $closed){try{$cin.Close()}catch{};$closed=$true};continue};if($ik -ne 'I'){exit 1};if($need -eq 0){$need=-1};continue}
$m=[Math]::Min($need,$script:il-$script:ip)
if($drop){$script:ip+=$m}else{$wt=$cin.WriteAsync($ib,$script:ip,$m);$script:ip+=$m}
$need-=$m;if($need -eq 0){$need=-1};continue}
$rt=$MI.ReadAsync($ib,0,$ib.Length)}
$ts=@();foreach($t in @($ot,$et,$rt,$wt)){if($t -ne $null){$ts+=$t}}
$null=[Threading.Tasks.Task]::WaitAny([Threading.Tasks.Task[]]$ts)
if($rt -ne $null -and $rt.IsCompleted){$script:il=$rt.Result;$script:ip=0;$rt=$null;if($script:il -le 0){exit 0}}
if($wt -ne $null -and $wt.IsCompleted){if($wt.IsFaulted){$drop=$true};$wt=$null}
if($ot -ne $null -and $ot.IsCompleted){$r=0;if(-not $ot.IsFaulted){$r=$ot.Result};if($r -le 0){$ot=$null}else{Frame 'O' $ob $r;$ot=$p.StandardOutput.BaseStream.ReadAsync($ob,0,$ob.Length)}}
if($et -ne $null -and $et.IsCompleted){$r=0;if(-not $et.IsFaulted){$r=$et.Result};if($r -le 0){$et=$null}else{Frame 'R' $eb $r;$et=$p.StandardError.BaseStream.ReadAsync($eb,0,$eb.Length)}}
if($ot -eq $null -and $et -eq $null -and -not $closed -and $p.HasExited){$drop=$true}}
$p.WaitForExit();$x=$U8.GetBytes([string]$p.ExitCode);Frame 'X' $x $x.Length;$p.Dispose()}
"#;

/// 返回通过 `ssh` 在远端运行的 PowerShell 帧服务端启动脚本。
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn ps_frame_server_script() -> String {
    let args = format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
        encode_ps(PS_BOOTSTRAP)
    );
    format!("$BOOT='{args}'\n{PS_PREAMBLE}{PS_FRAME_SERVER}")
}

/// 构造 Windows 进程命令行参数串（遵循 C 运行时引号规则）。
pub(super) fn win_cmdline(args: &[Vec<u8>]) -> String {
    let mut parts = Vec::with_capacity(args.len());
    for arg in args {
        let s = String::from_utf8_lossy(arg);
        if s.is_empty() {
            parts.push("\"\"".to_owned());
            continue;
        }
        if !s.contains([' ', '\t', '"']) {
            parts.push(s.into_owned());
            continue;
        }
        let mut out = String::from('"');
        let mut slashes = 0usize;
        for b in s.chars() {
            match b {
                '\\' => {
                    slashes += 1;
                    out.push('\\');
                }
                '"' => {
                    for _ in 0..slashes {
                        out.push('\\');
                    }
                    slashes = 0;
                    out.push_str("\\\"");
                }
                _ => {
                    slashes = 0;
                    out.push(b);
                }
            }
        }
        for _ in 0..slashes {
            out.push('\\');
        }
        out.push('"');
        parts.push(out);
    }
    parts.join(" ")
}

/// 去掉 PowerShell 非控制台 stderr 中的 `#< CLIXML` 进度标签，保留其中的错误正文。
pub(super) fn strip_clixml(stderr: &str) -> String {
    let mut out = String::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        if trimmed == "#< CLIXML" {
            continue;
        }
        if trimmed.starts_with("<Objs ") {
            let mut rest = trimmed;
            while let Some(start) = rest.find("<S S=\"Error\">") {
                let after = &rest[start + "<S S=\"Error\">".len()..];
                let Some(end) = after.find("</S>") else {
                    break;
                };
                let msg = after[..end]
                    .replace("_x000D__x000A_", "\n")
                    .replace("_x000A_", "\n")
                    .replace("_x000D_", "")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&apos;", "'")
                    .replace("&amp;", "&");
                out.push_str(&msg);
                rest = &after[end + "</S>".len()..];
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end_matches(['\r', '\n']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 按 C 运行时的规则把命令行拆回参数（CommandLineToArgvW 的逆运算）。
    fn split_cmdline(line: &str) -> Vec<String> {
        let chars: Vec<char> = line.chars().collect();
        let mut args = Vec::new();
        let mut i = 0usize;
        loop {
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                i += 1;
            }
            if i >= chars.len() {
                return args;
            }
            let mut cur = String::new();
            let mut quoted = false;
            let mut slashes = 0usize;
            while i < chars.len() {
                let c = chars[i];
                i += 1;
                if c == '\\' {
                    slashes += 1;
                    continue;
                }
                if c == '"' {
                    for _ in 0..slashes / 2 {
                        cur.push('\\');
                    }
                    if slashes % 2 == 1 {
                        cur.push('"');
                    } else {
                        quoted = !quoted;
                    }
                    slashes = 0;
                    continue;
                }
                for _ in 0..slashes {
                    cur.push('\\');
                }
                slashes = 0;
                if !quoted && (c == ' ' || c == '\t') {
                    break;
                }
                cur.push(c);
            }
            for _ in 0..slashes {
                cur.push('\\');
            }
            args.push(cur);
        }
    }

    fn round_trip(args: &[&str]) -> Vec<String> {
        let raw: Vec<Vec<u8>> = args.iter().map(|a| a.as_bytes().to_vec()).collect();
        split_cmdline(&win_cmdline(&raw))
    }

    #[test]
    fn win_cmdline_round_trips_quotes_whitespace_and_backslashes() {
        // 带空格的参数里的引号只能转义一次，否则 Windows 远端会把它拆成两个参数。
        let cases: &[&[&str]] = &[
            &["commit", "-m", "fix: handle \"two words\" correctly"],
            &["echo", "hello world"],
            &["echo", ""],
            &["q", "say \"hi\""],
            &["Git 提交", "-m", "--author=\"张三 <a@b.c>\" 修复"],
            &["trail", "ends with backslash\\", "x"],
            &["C:\\Program Files\\Winc\\", "spaced"],
            &["a\\\\b", "c d"],
            &["tab\there"],
        ];
        for case in cases {
            let expected: Vec<String> = case.iter().map(|s| (*s).to_owned()).collect();
            assert_eq!(round_trip(case), expected);
        }
    }

    #[test]
    fn win_cmdline_leaves_plain_arguments_unquoted() {
        let raw = vec![b"status".to_vec(), b"--short".to_vec()];
        assert_eq!(win_cmdline(&raw), "status --short");
    }

    #[test]
    fn base64_and_ps_encoding_match_reference() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_ps("A"), "QQA=");
    }

    #[test]
    fn ps_script_embeds_arguments_as_base64() {
        let script = ps_script("$A[0]", &[b"two words", b"quote\"d"]);
        assert!(script.ends_with("$A[0]"));
        assert!(script.contains("dHdvIHdvcmRz"));
    }

    #[test]
    fn strip_clixml_keeps_error_text() {
        let raw = "#< CLIXML\n<Objs Version=\"1.1.0.1\"><S S=\"Error\">cat: No such file_x000D__x000A_</S></Objs>\n";
        assert_eq!(strip_clixml(raw), "cat: No such file");
    }
}
