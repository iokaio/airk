# SPDX-License-Identifier: Apache-2.0
"""Compile and execute actual Inno events with an inert payload and isolated roots.
No native AIRK state, PATH, icons, uninstall registration or network is touched.
"""
import argparse
import collections
import contextlib
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import uuid

import time
import re

if __package__:
    from . import inno_setup
else:
    import inno_setup

ROOT = Path(__file__).resolve().parent.parent
RUNS = []
SOURCE = ROOT / "installers/windows/airk-service.iss"
CSC = Path("C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe")
INDEX_FINISH = {
    "true": "Your indexes and saved service settings were kept.",
    "reindex": "AIRK queued these indexes for rebuilding. Check their status in AIRK Management.",
    "reindex_refused": "AIRK could not queue a rebuild for every index. Try Rebuild index in AIRK Management.",
}
LEFTOVER_REMOVALS = (
    "uninstall-visible-leftovers", "uninstall-visible-purge-leftovers",
    "uninstall-plain-leftovers", "uninstall-silent-leftovers",
)
LEFTOVER_SUMMARY = "Fixture kept a recovery folder."
PAGE_EVENT = "fixture wizard page:"
CONSENT_EVENT = "fixture consent dialog:"
# What each page event reports, in order, and where Setup reads it.
WIZARD_PAGE = {
    "page": "CurPageID", "data_page": "DataPage.ID", "form": "WizardForm.Handle",
    "next_button": "WizardForm.NextButton.Handle", "back": "WizardForm.BackButton.Handle",
    "accept": "WizardForm.LicenseAcceptedRadio.Handle", "data_edit": "DataPage.Edits[0].Handle",
    "license_page": "wpLicense", "preparing": "wpPreparing", "ready": "wpReady",
    "disclosure": "DisclosurePage.ID", "ready_memo": "WizardForm.ReadyMemo.Handle",
    "disclosure_memo": "DisclosureMemo.Handle", "acknowledgement": "AcknowledgeBox.Handle",
}
WizardPage = collections.namedtuple("WizardPage", WIZARD_PAGE)

STUB = r'''
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Web.Script.Serialization;
// Native setup writes paths of any length, so this stand-in does too.
[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.6.2")]
class Stub {
 static string AnyLength(string path) { return path.Length<260?path:@"\\?\"+path; }
 [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
 [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr p,int c,IntPtr b,int n,out int r);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateMutex(IntPtr a,bool o,string n);
 [DllImport("kernel32.dll",SetLastError=true)] static extern IntPtr OpenProcess(int a,bool i,int p);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)]
 static extern bool QueryFullProcessImageNameW(IntPtr process,int flags,StringBuilder path,ref int length);
 [DllImport("kernel32.dll",SetLastError=true)] static extern bool DuplicateHandle(IntPtr a,IntPtr b,IntPtr c,out IntPtr d,int e,bool f,int g);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)]
 static extern IntPtr CreateFileW(string path,uint access,uint share,IntPtr security,uint creation,uint flags,IntPtr template);
 static int ParentPid() {
  IntPtr data=Marshal.AllocHGlobal(IntPtr.Size*6);int length;
  try {
   if(NtQueryInformationProcess(GetCurrentProcess(),0,data,IntPtr.Size*6,out length)!=0)
    throw new Exception("direct parent process is unavailable");
   return Marshal.ReadIntPtr(data,IntPtr.Size*5).ToInt32();
  } finally { Marshal.FreeHGlobal(data); }
 }
 static string Lease() {
  IntPtr target=OpenProcess(0x40,false,ParentPid()),mutex=CreateMutex(IntPtr.Zero,false,"Local\\MUTEX_NAME"),result;
  if(!DuplicateHandle(GetCurrentProcess(),mutex,target,out result,0,false,2)) throw new Exception("inert mutex duplication failed");
  CloseHandle(target);CloseHandle(mutex);return result.ToInt64().ToString();
 }
 // The data that an earlier uninstall kept: its storage scalar and base folder.
 const string KEPT_ID="6c6c6c6c6c6c6c6c6c6c6c6c6c6c6c6c";
 static readonly string SETTLED_TOKEN=new String('5',64);
 static string[] KeptData() {
  string path=Path.Combine(FIXTURE_ROOT,"fixture-kept-data.txt");
  return File.Exists(path)?File.ReadAllLines(path):null;
 }
 static string Scoped(string root, string candidate) {
  string prefix=Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar;
  string full=Path.GetFullPath(candidate);
  if(!Path.IsPathRooted(candidate) || !full.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))
   throw new Exception("fixture observation falls outside its own root");
  string cursor=prefix.TrimEnd(Path.DirectorySeparatorChar);
  foreach(string part in full.Substring(prefix.Length).Split(Path.DirectorySeparatorChar)) {
   cursor=Path.Combine(cursor,part);
   try {
    if((File.GetAttributes(cursor)&FileAttributes.ReparsePoint)!=0)
     throw new Exception("fixture observation is redirected");
   } catch(FileNotFoundException) { break; }
     catch(DirectoryNotFoundException) { break; }
  }
  return full;
 }
 static void ObserveLauncher(string folder,string installed) {
  // Match the native inspector's process rights: duplicate handles, read
  // process memory, and query standard and limited process information.
  const int inspectionAccess=0x40 | 0x10 | 0x400 | 0x1000;
  IntPtr parent=OpenProcess(inspectionAccess,false,ParentPid());
  if(parent==IntPtr.Zero)
   throw new Exception("direct parent would not grant inspection access: "+Marshal.GetLastWin32Error());
  try {
   var image=new StringBuilder(32768);
   int length=image.Capacity;
   if(!QueryFullProcessImageNameW(parent,0,image,ref length))
    throw new Exception("could not resolve the direct parent image: "+Marshal.GetLastWin32Error());
   string launcher=Scoped(SCENARIO_ROOT,image.ToString());
   if(!String.Equals(Path.GetFileName(launcher),"_unins.tmp",StringComparison.OrdinalIgnoreCase))
    throw new Exception("direct parent is not Inno's second-phase copy: "+launcher);
   using(var installedFile=File.Open(installed,FileMode.Open,FileAccess.Read,FileShare.Read))
   using(var launcherFile=File.Open(launcher,FileMode.Open,FileAccess.Read,FileShare.Read))
   using(var sha=SHA256.Create()) {
    if(launcherFile.Length!=installedFile.Length)
     throw new Exception("direct parent image length differs from the installed uninstaller");
    string expected=BitConverter.ToString(sha.ComputeHash(installedFile)).Replace("-","").ToLowerInvariant();
    string observed=BitConverter.ToString(sha.ComputeHash(launcherFile)).Replace("-","").ToLowerInvariant();
    if(observed!=expected)
     throw new Exception("direct parent image SHA-256 differs from the installed uninstaller");
    string observation=new JavaScriptSerializer().Serialize(new {
     image=launcher, bytes=launcherFile.Length, sha256=observed, access=inspectionAccess
    });
    File.WriteAllText(Path.Combine(folder,"observed-inno-launcher.json"),observation,new UTF8Encoding(false));
   }
  } finally { CloseHandle(parent); }
 }
 static void InstallerResult(string folder,string state,string action) {
  File.WriteAllText(Path.Combine(folder,"installer-result.json"),
   "{\"schema\":\"airk-installer-result/1\",\"state\":\""+state+"\",\"action\":\""+action+"\"}",new UTF8Encoding(false));
 }
 static IEnumerable<string> PrivateJson(string directory) {
  foreach(string file in Directory.GetFiles(directory,"*.json"))
   yield return Scoped(FIXTURE_ROOT,file);
  foreach(string child in Directory.GetDirectories(directory))
   foreach(string file in PrivateJson(Scoped(FIXTURE_ROOT,child)))
    yield return file;
 }
 static Dictionary<string,object> Operation(string path) {
  var value=new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(File.ReadAllText(Scoped(FIXTURE_ROOT,path)));
  var locations=(Dictionary<string,object>)value["locations"];
  foreach(string role in new[]{"program","data","state","cache","logs"})
   Scoped(SCENARIO_ROOT,(string)locations[role]);
  return value;
 }
 static string ActiveRequest() {
  string marker=Path.Combine(FIXTURE_ROOT,"fixture-active-request.txt");
  return File.Exists(marker)?Scoped(FIXTURE_ROOT,File.ReadAllText(marker)):null;
 }
 static string RetainRequest(string path,string folder) {
  string saved=Scoped(FIXTURE_ROOT,Path.Combine(folder,"operation-request.json"));
  if (!File.Exists(saved)) File.Copy(path,saved);
  if (!File.ReadAllBytes(path).SequenceEqual(File.ReadAllBytes(saved))) throw new InvalidDataException("the original Inno recovery request changed");
  return saved;
 }
 static string Digest(string file) {
  using (var input=File.OpenRead(Scoped(FIXTURE_ROOT,file)))
  using (var sha=SHA256.Create())
   return BitConverter.ToString(sha.ComputeHash(input)).Replace("-","").ToLowerInvariant();
 }
 static bool RetainedRemovalMatches(string active,string incomingFolder,Dictionary<string,object> original) {
  string saved=Path.GetDirectoryName(active), outer=Path.GetDirectoryName(saved);
  if (!Path.GetFileName(saved).StartsWith("airk-setup-") || !Path.GetFileName(outer).StartsWith("airk-setup-recovery-")) return false;
  string inventory=(string)original["payload_inventory_sha256"];
  return Digest(Path.Combine(saved,"payload-inventory.json"))==inventory
      && Digest(Path.Combine(incomingFolder,"payload-inventory.json"))==inventory
      && Digest(Path.Combine(outer,"airk-setup.exe"))==Digest(System.Reflection.Assembly.GetExecutingAssembly().Location);
 }
 static void Admit(string path,string folder) {
  File.WriteAllText(Path.Combine(FIXTURE_ROOT,"fixture-active-request.txt"),RetainRequest(path,folder));
 }
 static bool IsRemoval(Dictionary<string,object> value) {
  return (string)value["kind"]=="uninstall" || (string)value["kind"]=="purge";
 }
 static bool SameRequestScope(Dictionary<string,object> incoming,Dictionary<string,object> original) {
  if ((string)incoming["requested_by"]!="inno" || (string)original["requested_by"]!="inno"
      || IsRemoval(incoming)!=IsRemoval(original)
      || (string)incoming["payload_inventory_sha256"]!=(string)original["payload_inventory_sha256"]) return false;
  var selected=(Dictionary<string,object>)incoming["locations"];
  var saved=(Dictionary<string,object>)original["locations"];
  return (string)selected["program"]==(string)saved["program"];
 }
 static string AuthorityFolder(Dictionary<string,object> value,string fallback) {
  string key=(string)value["operation_id"];
  string active=ActiveRequest();
  if (active!=null && (string)Operation(active)["operation_id"]==key) return Path.GetDirectoryName(active);
  foreach(string candidate in PrivateJson(FIXTURE_ROOT)) {
   if(Path.GetFileName(Path.GetDirectoryName(candidate))=="recovery-projection") continue;
   try {
    var other=new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(File.ReadAllText(candidate));
    if(other!=null && other.ContainsKey("operation_id") && (string)other["operation_id"]==key) return Path.GetDirectoryName(candidate);
   } catch { }
  }
  return fallback;
 }
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern bool CreateHardLinkW(string link,string existing,IntPtr security);
 // .NET accepts no stream name in a path.
 static void WriteStream(string path,string text) {
  IntPtr handle=CreateFileW(path,0x40000000,0,IntPtr.Zero,2,0,IntPtr.Zero);
  if (handle==new IntPtr(-1)) throw new IOException("stream "+path);
  using (var stream=new FileStream(new Microsoft.Win32.SafeHandles.SafeFileHandle(handle,true),FileAccess.Write)) {
   byte[] bytes=new UTF8Encoding(false).GetBytes(text); stream.Write(bytes,0,bytes.Length);
  }
 }
 // Another program puts its own entries into the uninstaller's private folder,
 // also under names that the uninstaller uses. The case names what it does.
 static void Plant(string folder) {
  string cases=Path.Combine(FIXTURE_ROOT,"plant-foreign");
  if (!File.Exists(cases)) return;
  string root=Path.GetDirectoryName(folder), canary=Path.Combine(FIXTURE_ROOT,"linked-canary.txt");
  const string text="not from AIRK";
  foreach (string name in File.ReadAllLines(cases)) {
   if (name=="files") {
    File.WriteAllText(Path.Combine(root,"notes.txt"),text);
    File.WriteAllText(Path.Combine(folder,"notes.txt"),text);
    Directory.CreateDirectory(Path.Combine(folder,"mine"));
    File.WriteAllText(Path.Combine(folder,"mine","inner.txt"),text);
   }
   if (name=="hard links") {
    string inventory=Path.Combine(folder,"payload-inventory.json");
    File.Delete(inventory);
    foreach (string link in new[]{inventory,Path.Combine(root,"linked.txt")})
     if (!CreateHardLinkW(link,canary,IntPtr.Zero)) throw new IOException("hard link");
   }
   if (name=="replaced file") {
    string preview=Path.Combine(folder,"operation-preview.json");
    File.Move(preview,Path.Combine(folder,"moved.json"));
    File.WriteAllText(preview,text);
   }
   if (name=="changed file") File.WriteAllText(Path.Combine(folder,"operation-preview.json"),text);
   if (name=="file stream") WriteStream(Path.Combine(folder,"operation-preview.json")+":note",text);
   if (name=="folder stream") WriteStream(folder+":note",text);
   if (name=="own folder stream") WriteStream(root+":note",text);
   if (name=="replaced folder") {
    string child=Path.Combine(root,"recovery-projection");
    Directory.Move(child,Path.Combine(root,"moved-projection"));
    Directory.CreateDirectory(child);
    File.WriteAllText(Path.Combine(child,"operation-request.json"),text);
   }
  }
 }
 static int Main(string[] args) {
  try { return Dispatch(args); }
  catch (Exception error) { Console.Error.WriteLine(error.Message); return 92; }
 }
 static string Argument(string[] args,string key) {
  int at=Array.IndexOf(args,key);
  return at>=0 && at+1<args.Length ? args[at+1] : null;
 }
 static void Scalar(string folder,string field,string value) {
  File.WriteAllText(AnyLength(Path.Combine(folder,field+".txt")),value+"\n",new UTF8Encoding(false));
 }
 static int Dispatch(string[] args) {
  if (args.Length < 4 || args[0] != "__airk_role") return 90;
  string op=Scoped(FIXTURE_ROOT,args[3]), folder=Path.GetDirectoryName(op);
  var value=Operation(op);
  string installedRequest=Path.Combine(FIXTURE_ROOT,"fixture-installed-request.json");
  string upgradeOutcome=Path.Combine(FIXTURE_ROOT,"fixture-upgrade-index-outcome.txt");
  bool retainedUpgrade=File.Exists(upgradeOutcome) && (string)value["kind"]=="upgrade";
  if (Array.IndexOf(args,"--retire-finished-setup")>=0) {
   string continuations=Path.Combine(FIXTURE_ROOT,"fixture-cleanup-continuations.jsonl");
   if (File.Exists(continuations)) {
    string original=ActiveRequest();
    string prior=Path.Combine(Path.GetDirectoryName(Path.GetDirectoryName(original)),"wrapper-outcome.txt");
    string current=Path.Combine(Path.GetDirectoryName(folder),"wrapper-outcome.txt");
    File.AppendAllText(continuations,new JavaScriptSerializer().Serialize(new {
     original=original, cleanup_request=op, original_hash=Digest(original), cleanup_hash=Digest(op),
     original_outcome=File.Exists(prior)?File.ReadAllText(prior):null,
     wrapper_outcome=File.ReadAllText(current)
    })+"\n");
   }
   if (!retainedUpgrade && !File.Exists(Path.Combine(FIXTURE_ROOT,"show-uninstall-leftovers"))) return 0;
   string stage=Path.GetDirectoryName(Scoped(SCENARIO_ROOT,System.Reflection.Assembly.GetExecutingAssembly().Location));
   string notice=Scoped(SCENARIO_ROOT,Argument(args,"--projection-dir"));
   if (!Path.GetFileName(stage).StartsWith("airk-setup-cleanup-")
       || Path.GetFileName(notice)!="airk-cleanup-notice"
       || !notice.StartsWith(Path.Combine(SCENARIO_ROOT,"scratch")+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)
       || !Directory.Exists(notice)) throw new IOException("fixture cleanup notice is not in Inno's private Temp");
   const string summary="Fixture kept a recovery folder.";
   foreach (string name in new[]{"leftovers.txt","leftovers-summary.txt"})
    using (var writer=new StreamWriter(new FileStream(Path.Combine(notice,name),FileMode.CreateNew),new UTF8Encoding(false)))
     writer.WriteLine(summary);
   Console.Error.WriteLine(summary);
   return 0;
  }
  if (Array.IndexOf(args,"--project-installed-locations")>=0) {
   var installed=(Dictionary<string,object>)Operation(installedRequest)["locations"];
   if ((string)installed["program"]!=Argument(args,"--installed-program")
       || folder!=Argument(args,"--projection-dir")) return 96;
   // Beside the folder: native setup leaves no such file for the uninstaller.
   File.WriteAllBytes(Path.Combine(FIXTURE_ROOT,"observed-installed-location-probe.json"),File.ReadAllBytes(op));
   foreach(string role in new[]{"program","data","state","cache","logs"})
    Scalar(folder,"installed-location-"+role,(string)installed[role]);
   return 0;
  }
  if (Array.IndexOf(args,"--recovery-field")>=0) {
   string field=args[Array.IndexOf(args,"--recovery-field")+1];
   string authority=AuthorityFolder(value,folder);
   string projected;
   if(field=="wrapper-lock-handle") {
    string probe=Path.Combine(FIXTURE_ROOT,"fixture-lock-projection-once.txt");
    if (File.Exists(probe) && File.ReadAllText(probe)=="request refusal") {
     File.WriteAllText(probe,folder);
     Scalar(folder,"error","setup_lock_busy: fixture projection refused");
     return 96;
    }
    if ((string)value["kind"]=="uninstall" && File.Exists(Path.Combine(FIXTURE_ROOT,"reject-wrapper-lock"))) {
     File.WriteAllText(Path.Combine(folder,"error.txt"),"installation_in_progress: An AIRK uninstall is not finished. The original resume command is in wrapper-outcome.txt in the earlier airk-setup-recovery-* folder.");
     return 96;
    }
    projected=Lease();
   }
   else if(field=="matching-inno-request" || field=="matching-inno-removal" || field=="inno-removal-request") {
    string active=ActiveRequest();
    string retryCase=Path.Combine(FIXTURE_ROOT,"fixture-retry-case");
    string lookup=Path.Combine(FIXTURE_ROOT,"fixture-retried-lookup");
    if (active!=null && field=="matching-inno-request" && File.Exists(retryCase)
      && File.ReadAllText(retryCase)=="setup-retry-admitted" && !File.Exists(lookup)) {
     File.WriteAllText(lookup,"next lookup succeeds");
     Scalar(folder,"error","installation_in_progress: fixture lookup was temporarily refused");
     return 96;
    }
    var original=active==null?null:Operation(active);
    bool removing=IsRemoval(value);
    bool matches=original!=null && SameRequestScope(value,original)
     && (removing || !File.Exists(Path.Combine(Path.GetDirectoryName(active),"setup-settled")));
    projected="";
    if (field=="matching-inno-removal" && original!=null && IsRemoval(original) && !matches
        && !File.Exists(Path.Combine(Path.GetDirectoryName(active),"setup-settled"))) {
     File.WriteAllText(Path.Combine(folder,"error.txt"),"The saved uninstall still owns setup.");
     return 96;
    }
    if (field=="inno-removal-request") {
     if (!removing || !matches) {
      File.WriteAllText(Path.Combine(folder,"error.txt"),"The saved Inno uninstall names a different package or folders.");
      return 96;
     }
     if (!RetainedRemovalMatches(active,folder,original)) {
      File.WriteAllText(Path.Combine(folder,"error.txt"),"the verified saved uninstall request, image or inventory is missing");
      return 96;
     }
     projected=active;
    } else if (matches) {
     try {
      string intent=Path.Combine(Path.GetDirectoryName(active),"fixture-alias-intent.txt");
      if (File.Exists(intent)) File.Copy(intent,Path.Combine(folder,"fixture-alias-intent.txt"),true);
      projected=RetainRequest(active,folder);
     }
     catch (InvalidDataException error) {
      File.WriteAllText(Path.Combine(folder,"error.txt"),error.Message);
      return 96;
     }
     var incomingOptions=(Dictionary<string,object>)value["options"];
     var savedOptions=(Dictionary<string,object>)original["options"];
     if (field=="matching-inno-request" && removing && (string)incomingOptions["delete_indexes"]!=(string)savedOptions["delete_indexes"]) {
      File.WriteAllText(Path.Combine(folder,"error.txt"),"The active uninstall has a different deletion choice. Continue it with the exact request at "+projected+".");
      return 96;
     }
    }
   }
   else if(field=="delete-indexes") projected=(string)((Dictionary<string,object>)value["options"])["delete_indexes"];
   else if(field=="removal-pristine") projected=IsRemoval(value) && !File.Exists(Path.Combine(authority,"removal-started"))?"true":"false";
   else if(field=="completion-required") projected=File.Exists(Path.Combine(authority,"native-completed"))?"false":"true";
   else if(field=="placement-required") projected=(File.Exists(Path.Combine(authority,"native-completed")) || File.Exists(Path.Combine(authority,"native-placed")))?"false":"true";
   else if(field=="operation-id") projected=(string)value["operation_id"];
   else if(field=="requested-by") projected=(string)value["requested_by"];
   else if(field=="inventory-sha256") projected=(string)value["payload_inventory_sha256"];
   else if(field=="kind") projected=(string)value["kind"];
   else if(field=="keeps-indexes") {
    string kind=(string)value["kind"];
    string[] kept=KeptData();
    if (retainedUpgrade && File.Exists(Path.Combine(authority,"native-completed")))
     projected=File.ReadAllText(upgradeOutcome);
    else if (kept!=null && ((string)((Dictionary<string,object>)value["locations"])["data"]).Contains(KEPT_ID))
     projected=kept.Length>2?kept[2]:kept[0]=="kept"?"true":"reindex";
    else projected=(kind=="repair" || (kind=="upgrade" && !File.Exists(Path.Combine(FIXTURE_ROOT,"fixture-verified-1915.json"))))?"true":"false";
   }
   else if(field=="start") projected=(bool)((Dictionary<string,object>)value["options"])["start"]?"true":"false";
   else projected=(string)((Dictionary<string,object>)value["locations"])[field];
   File.WriteAllText(AnyLength(Path.Combine(folder,"recovery-"+field+".txt")),projected,new UTF8Encoding(false));
   if (field=="matching-inno-removal") Plant(folder);
   Console.Write(projected); return 0;
  }
  if (Array.IndexOf(args,"--finish-inno-removal")>=0) {
   var locations=(Dictionary<string,object>)value["locations"];
   string program=Scoped(SCENARIO_ROOT,(string)locations["program"]);
   string[] logs=Directory.GetFiles(program,"unins*.dat");
   if ((string)value["kind"]!="uninstall" || logs.Length!=1) return 95;
   try {
    using (var stream=File.Open(Scoped(SCENARIO_ROOT,logs[0]),FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
     File.WriteAllText(Path.Combine(folder,"error.txt"),"Inno released its DAT before native finish");
     return 95;
    }
   } catch (IOException error) {
    if ((Marshal.GetHRForException(error)&0xffff)!=32) throw;
   }
   File.WriteAllText(Path.Combine(folder,"observed-exclusive-dat.txt"),"sharing violation");
   string exe=Scoped(SCENARIO_ROOT,Path.ChangeExtension(logs[0],".exe"));
   IntPtr handle=CreateFileW(exe,0x80010000,5,IntPtr.Zero,3,0x00200000,IntPtr.Zero);
   if (handle==new IntPtr(-1)) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"Inno EXE delete access refused: "+Marshal.GetLastWin32Error());
    return 95;
   }
   CloseHandle(handle);
   try {
    ObserveLauncher(folder,exe);
   } catch(Exception error) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"Could not verify the direct Inno launcher: "+error.Message);
    return 95;
   }
   if (File.Exists(Path.Combine(folder,"reject-program-cleanup"))) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"inert program cleanup refused");
    return 96;
   }
   File.Copy(op, Path.Combine(folder,"observed-program-cleanup.json"), true);
   if (File.Exists(Path.Combine(FIXTURE_ROOT,"show-uninstall-leftovers")))
    File.WriteAllText(Path.Combine(folder,"leftovers-summary.txt"),"Fixture project files were preserved.",new UTF8Encoding(false));
   return 0;
  }
  File.AppendAllText(Path.Combine(folder,"phase-events.txt"),String.Join(" ",args)+"\n");
  File.Copy(op, Path.Combine(folder,"observed-operation.json"), true);
  string occupy=Path.Combine(FIXTURE_ROOT,"fixture-occupy.txt");
  if (Array.IndexOf(args,"--restore-settings-folders")>=0) return 0;
  if (Array.IndexOf(args,"--probe-cli-alias")>=0) {
   Scalar(folder,"cli-alias-probe","available");
   return 0;
  }
  if (Array.IndexOf(args,"--confirm-review")>=0) {
   string retries=Path.Combine(FIXTURE_ROOT,"fixture-interactive-retries.jsonl");
   if (File.Exists(retries)) {
    int attempt=File.ReadAllLines(retries).Length;
    File.AppendAllText(retries,new JavaScriptSerializer().Serialize(value)+"\n");
    File.AppendAllText(Path.Combine(FIXTURE_ROOT,"fixture-confirm-deadlines.txt"),
     Argument(args,"--wait-until")+"\n");
    string fixture=File.ReadAllText(Path.Combine(FIXTURE_ROOT,"fixture-retry-case"));
    if (fixture=="setup-retry-admitted" && ActiveRequest()!=null) {
     Scalar(folder,"error","setup_review_refused: resume the original admitted operation without placement review arguments");
     return 96;
    }
    if (attempt==0 && fixture!="setup-retry-admitted") {
     if (fixture.EndsWith("-rival")) {
      var rival=Operation(op);
      var locations=(Dictionary<string,object>)rival["locations"];
      locations["data"]=Scoped(SCENARIO_ROOT,Path.Combine(SCENARIO_ROOT,"other approved data"));
      rival["operation_id"]="5566778844332211aabbccddeeff0099";
      string rivalFolder=Path.Combine(FIXTURE_ROOT,"rival");
      Directory.CreateDirectory(rivalFolder);
      string rivalPath=Path.Combine(rivalFolder,"operation-request.json");
      File.WriteAllText(rivalPath,new JavaScriptSerializer().Serialize(rival)+"\n",new UTF8Encoding(false));
      Admit(rivalPath,rivalFolder);
     }
     string retryRefusal=fixture.StartsWith("setup-retry-expired") ? "setup_operation_refused: setup_operation_expired"
         : fixture.EndsWith("-rival") ? "setup_review_refused: resume the original admitted operation without placement review arguments"
         : "setup_action_changed: fixture review was refused";
     Scalar(folder,"error",retryRefusal);
     return 96;
    }
   }
   string winner=Path.Combine(FIXTURE_ROOT,"fixture-winner.txt");
   if (!File.Exists(winner)) return 0;
   string refusal=File.ReadAllText(winner);
   File.WriteAllText(Path.Combine(folder,"error.txt"),refusal,new UTF8Encoding(false));
   if (refusal.StartsWith("setup_already_current:")) InstallerResult(folder,"reviewed","reuse");
   else InstallerResult(folder,"failed","");
   return 1;
  }
  if (Array.IndexOf(args,"--retire-predecessor")>=0) {
   // Setup returns the exact token of its own review.
   return File.ReadAllText(Path.Combine(folder,"settled-predecessor.txt"))==SETTLED_TOKEN?0:97;
  }
  if (Array.IndexOf(args,"--report-complete")>=0) { InstallerResult(folder,"complete","install"); return 0; }
  if (Array.IndexOf(args,"--report-failure")>=0) {
   File.Copy(Path.Combine(folder,"failure.txt"),Path.Combine(folder,"observed-failure.txt"),true);
   InstallerResult(folder,"failed","");
   return 0;
  }
  string phase=Array.IndexOf(args,"--seal-inno")>=0?"seal":Array.IndexOf(args,"--prepare")>=0?"prepare":Array.IndexOf(args,"--plan")>=0?"plan":"complete";
  File.Copy(op, Path.Combine(folder,"observed-"+phase+".json"), true);
  if (Array.IndexOf(args,"--plan")>=0) {
   var locations=(Dictionary<string,object>)value["locations"];
   string index=Scoped(SCENARIO_ROOT,Path.Combine((string)locations["data"],"old-index"));
   string installedIndex=File.Exists(installedRequest) ? Scoped(SCENARIO_ROOT,
    Path.Combine((string)((Dictionary<string,object>)Operation(installedRequest)["locations"])["data"],"old-index")) : index;
   bool predecessor=(File.Exists(index) && File.ReadAllText(index)=="predecessor index")
    || (File.Exists(installedIndex) && File.ReadAllText(installedIndex)=="predecessor index");
   string replacementFixture=Path.Combine(FIXTURE_ROOT,"fixture-verified-1915.json");
   var verified=File.Exists(replacementFixture)
    ?new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(File.ReadAllText(replacementFixture)):null;
   bool misplaced=verified!=null && (string)locations["program"]!=(string)verified["program"];
   string blocker=misplaced?"in_place_program_mismatch: use the installed program"
    :predecessor && verified==null?"clean_break_uninstall_required: complete the installed AIRK Service's owned uninstall":"";
   string blockers=blocker!=""?"[\""+blocker+"\"]":"[]";
   File.WriteAllText(Path.Combine(folder,"plan.json"),verified!=null?"opaque disclosure fixture"
    :"{\"kind\":\"install\",\"location_problems\":[],\"blockers\":"+blockers+"}",new UTF8Encoding(false));
   if (File.Exists(Path.Combine(FIXTURE_ROOT,"fixture-settled-predecessor.txt")))
    File.WriteAllText(Path.Combine(folder,"settled-predecessor.txt"),SETTLED_TOKEN,new UTF8Encoding(false));
   if (Array.IndexOf(args,"--managed-placement-review")<0) {
    File.WriteAllText(Path.Combine(folder,"plan.txt"),predecessor?blocker:"Isolated inert fixture");
    return 0;
   }
   string id=(string)value["operation_id"];
   string[] kept=KeptData();
   if (kept!=null && kept[0]=="other-version") kept=null;
   string[] unchosen=(Argument(args,"--review-unchosen-bases")??"").Split(',');
   if (kept!=null && new[]{"data","state","cache","logs"}.Any(role=>{
     string chosen=Argument(args,"--review-"+role+"-base");
     return chosen!=null && !unchosen.Contains(role) && !String.Equals(chosen,kept[1],StringComparison.OrdinalIgnoreCase); })) kept=null;
   if (kept!=null && kept[0]=="refused") {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"kept_data_unverified: inert kept data refusal",new UTF8Encoding(false));
    return 1;
   }
   Scalar(folder,"plan-operation-id",id);
   string installId=verified!=null?(string)verified["install_id"]:id;
   string offered=Path.Combine(FIXTURE_ROOT,"fixture-action.txt");
   string action=File.Exists(offered)?File.ReadAllText(offered):verified!=null?"replace":"install";
   Scalar(folder,"plan-action",action);
   InstallerResult(folder,"reviewed",action);
   Scalar(folder,"plan-kind",action=="reuse"||action=="repair"||action=="new-settings"?"repair":verified!=null||action=="upgrade"?"upgrade":"install");
   Scalar(folder,"plan-transition",verified!=null?"predecessor_replacement":action=="upgrade"||action=="new-settings"?"retain_trim":"fresh");
   Scalar(folder,"plan-install-id",installId);
   Scalar(folder,"plan-storage",kept!=null?kept[0]:"new");
   Scalar(folder,"plan-prior-record-sha256",verified!=null?(string)verified["record_sha256"]:"none");
   Scalar(folder,"plan-has-location-problems","false");
   Scalar(folder,"plan-has-blockers",blocker!=""?"true":"false");
   Scalar(folder,"plan-needs-predecessor-acknowledgement","false");
   Scalar(folder,"plan-location-program",(string)locations["program"]);
   foreach(string role in new[]{"data","state","cache","logs"}) {
    string selected=Argument(args,"--review-"+role+"-base");
    if (kept!=null) selected=kept[1];
    if (selected==null) selected=Path.GetDirectoryName(Path.GetDirectoryName((string)locations[role]));
    string leaf=role=="data"?"indexes":"service";
    selected=Scoped(SCENARIO_ROOT,selected);
    Scalar(folder,"plan-base-"+role,selected);
    Scalar(folder,"plan-location-"+role,Path.Combine(selected,"trim",kept!=null?KEPT_ID:installId,role,leaf));
   }
   File.WriteAllText(Path.Combine(folder,"plan.txt"),predecessor?blocker:"Isolated inert fixture"); return 0;
  }
  if (Array.IndexOf(args,"--prepare")>=0) {
   string retries=Path.Combine(FIXTURE_ROOT,"fixture-interactive-retries.jsonl");
   if (File.Exists(retries)) {
    string alias=Argument(args,"--cli-alias");
    if (Array.IndexOf(args,"--auto-cli-alias")>=0) alias="auto";
    if (Array.IndexOf(args,"--no-cli-alias")>=0) alias="none";
    string intent=Path.Combine(folder,"fixture-alias-intent.txt");
    string active=ActiveRequest();
    if (active!=null && File.Exists(intent) && alias!=null) {
     Scalar(folder,"error","CLI alias choice overrides the original admitted setup intent");
     return 96;
    }
    if (alias!=null) File.WriteAllText(intent,alias);
    File.AppendAllText(Path.Combine(FIXTURE_ROOT,"fixture-prepare-choices.txt"),
     (alias??"(none passed)")+"\n");
    int attempts=File.ReadAllLines(retries).Length;
    string fixture=File.ReadAllText(Path.Combine(FIXTURE_ROOT,"fixture-retry-case"));
    if (fixture=="setup-retry-admitted" && attempts==1 && active==null) {
     Admit(op,folder);
     Scalar(folder,"error","installation_files_in_use: fixture owner admitted before refusal");
     return 96;
    }
    if (fixture=="setup-retry" && (attempts==2 || attempts==3)) {
     Scalar(folder,"error",attempts==2 ? "index_storage_busy: fixture index is in use" : "setup_lock_busy: fixture lock was busy");
     return 96;
    }
   }
   Admit(op,folder);
   return 0;
  }
  if (phase=="complete" && File.Exists(Path.Combine(FIXTURE_ROOT,"fixture-interactive-retries.jsonl"))) {
   string intent=Path.Combine(folder,"fixture-alias-intent.txt");
   if (File.Exists(intent) && File.ReadAllText(intent)!="none") {
    var locs=(Dictionary<string,object>)value["locations"];
    string alias=Scoped(SCENARIO_ROOT,Path.Combine((string)locs["program"],"bin",File.ReadAllText(intent)+".cmd"));
    File.WriteAllText(alias,"inert chosen shortcut");
   }
  }
  if (Array.IndexOf(args,"--seal-inno")>=0) {
   if (retainedUpgrade && File.Exists(Path.Combine(FIXTURE_ROOT,"fixture-fail-seal"))) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"fixture seal refused after native completion");
    return 8;
   }
   if (SEAL_EXIT==0) {
    File.WriteAllText(Path.Combine(AuthorityFolder(value,folder),"setup-settled"),"settled");
    if (File.Exists(occupy)) File.WriteAllText(File.ReadAllText(occupy),"the caller file");
    File.Copy(op,installedRequest,true);
    File.WriteAllText(Path.Combine(FIXTURE_ROOT,"fixture-uninstall-app-path"),
      (string)((Dictionary<string,object>)value["locations"])["program"]);
   }
   return SEAL_EXIT;
  }
  if (IsRemoval(value)) {
   if (File.Exists(Path.Combine(folder,"refuse-unstarted-removal"))) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"removal_not_started: purge_refused: retire the separately stored project index");
    return 96;
   }
   string fresh=Path.Combine(FIXTURE_ROOT,"refuse-fresh-removal");
   if (File.Exists(fresh)) {
    string how=File.ReadAllText(fresh);
    // These are this fixture's own records. Native setup leaves none.
    foreach (string name in new[]{"phase-events.txt","observed-operation.json","observed-complete.json"}) File.Delete(Path.Combine(folder,name));
    Plant(folder);
    File.WriteAllText(Path.Combine(folder,"error.txt"),"removal_not_started: "+(how=="names folder"?"see "+Path.Combine(folder,"error.txt"):"Close VS Code first."));
    return 96;
   }
   Admit(op,folder);
   File.WriteAllText(Path.Combine(folder,"removal-started"),"removal started");
   if (File.Exists(Path.Combine(FIXTURE_ROOT,"interrupt-uninstall"))) {
    File.WriteAllText(Path.Combine(folder,"error.txt"),"fixture purge interrupted after admission");
    return 96;
   }
   var options=(Dictionary<string,object>)value["options"];
   if ((string)options["delete_indexes"]=="purge") {
    var acknowledgements=(Dictionary<string,object>)value["acknowledgements"];
    if (!(bool)acknowledgements["index_reset"]) return 93;
    var locations=(Dictionary<string,object>)value["locations"];
    string index=Scoped(SCENARIO_ROOT,Path.Combine((string)locations["data"],"old-index"));
    string record=Scoped(SCENARIO_ROOT,Path.Combine((string)locations["state"],"old-record"));
    if (File.ReadAllText(index)!="predecessor index" || File.ReadAllText(record)!="predecessor record") return 94;
    File.Delete(index);
    File.Delete(record);
   }
  }
  if (SAY_STARTER_ADVISORY) Console.Error.WriteLine("airk: warning: A Windows job may stop AIRK when the program that started it closes, even with Keep running on.");
  if (MARK_PLACED) File.WriteAllText(Path.Combine(folder,"native-placed"),"placed");
  File.WriteAllText(Path.Combine(folder,"error.txt"),"inert finalization refusal",new UTF8Encoding(false));
  if (FINAL_EXIT==0 || File.Exists(Path.Combine(folder,"resume-allowed"))
      || File.Exists(Path.Combine(FIXTURE_ROOT,"native-recovered"))) {
   File.WriteAllText(Path.Combine(folder,"native-completed"),"complete");
   if (retainedUpgrade && Path.GetFileName(op)=="operation.json") {
    string fixtureSummary=Path.Combine(FIXTURE_ROOT,"fixture-upgrade-index-summary.txt");
    if (File.Exists(fixtureSummary))
     File.Copy(fixtureSummary,Path.Combine(folder,"leftovers-summary.txt"));
    RetainRequest(op,folder);
    File.Delete(op);
    File.Delete(Path.Combine(folder,"error.txt"));
   }
   return 0;
  }
  return FINAL_EXIT;
 }
}
'''

def run(command, **kwargs):
    arguments=[str(x) for x in command]
    started=time.perf_counter()
    try:
        result=subprocess.run(arguments,stdin=subprocess.DEVNULL,capture_output=True,timeout=120,**kwargs)
    except subprocess.TimeoutExpired:
        RUNS.append({"command":arguments,"elapsed_seconds":time.perf_counter()-started,"timed_out":True})
        raise
    RUNS.append({"command":arguments,"elapsed_seconds":time.perf_counter()-started,"exit_code":result.returncode})
    return result



def fixture_path(root, candidate):
    """Reject out-of-root names before observing the filesystem."""
    candidate = Path(candidate)
    if not candidate.is_absolute() or ".." in candidate.parts:
        raise ValueError("fixture path is not an absolute contained path")
    try:
        relative = candidate.relative_to(root)
    except ValueError as error:
        raise ValueError("fixture path falls outside its own root") from error
    path = root
    for part in (None, *relative.parts):
        if part is not None:
            path /= part
        try:
            info = path.lstat()
        except FileNotFoundError:
            break
        if getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT or stat.S_ISLNK(info.st_mode):
            raise ValueError("fixture path traverses a redirected object")
    return candidate


SILENT_FLAGS = ("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JOB_OBJECT_UILIMIT_HANDLES = 0x01
JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS = 0x08
JOB_OBJECT_UILIMIT_GLOBALATOMS = 0x20
JOB_OBJECT_UILIMIT_DESKTOP = 0x40
JOB_OBJECT_UILIMIT_EXITWINDOWS = 0x80
JOB_OBJECT_UI_RESTRICTIONS = (
    JOB_OBJECT_UILIMIT_HANDLES | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS |
    JOB_OBJECT_UILIMIT_GLOBALATOMS | JOB_OBJECT_UILIMIT_DESKTOP | JOB_OBJECT_UILIMIT_EXITWINDOWS
)
PATH_ARGUMENTS = frozenset({"DIR", "DATA", "CACHE", "LOG", "AIRKRESULT", "AIRKOPERATION", "AIRKRECOVERYIMAGE"})
FLAG_ARGUMENTS = frozenset({
    "/AIRKREVIEW=1", "/AIRKAPPROVE=install", "/AIRKAPPROVE=repair", "/AIRKAPPROVE=upgrade", "/AIRKAPPROVE=new-settings",
    "/ACKNOWLEDGE-RESET", "/ACKNOWLEDGE-RESET=1", "/PURGE=1", "/SKIPPATHALIASCHECK",
})


def fixture_command(root, image, arguments, *, visible=False, retry_wizard=False):
    for argument in arguments:
        name, separator, value = argument.partition("=")
        if separator and name.removeprefix("/") in PATH_ARGUMENTS:
            fixture_path(root, Path(value))
        elif argument not in FLAG_ARGUMENTS:
            raise ValueError(f"unexpected installer fixture argument {name}")
    flags = ("/NORESTART",) if visible else SILENT_FLAGS
    if visible and not (Path(image).name.lower().startswith("unins") or
                        retry_wizard and Path(image) == root / "fixture.exe"):
        raise ValueError("only the isolated uninstaller or the retry fixture may run visibly")
    return [fixture_path(root, image), *flags, *arguments]


@contextlib.contextmanager
def private_desktop():
    """Create a desktop without switching the user's input desktop."""
    from ctypes import wintypes
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.CreateDesktopW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, ctypes.c_void_p,
                                      wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
    user32.CreateDesktopW.restype = wintypes.HANDLE
    user32.CloseDesktop.argtypes = [wintypes.HANDLE]
    user32.CloseDesktop.restype = wintypes.BOOL
    name = "AirkInstallerFixture-" + uuid.uuid4().hex
    desktop = user32.CreateDesktopW(name, None, None, 0, 0x10000000, None)
    if not desktop:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        yield name
    finally:
        if not user32.CloseDesktop(desktop):
            raise ctypes.WinError(ctypes.get_last_error())


def run_on_desktop(command, desktop, cwd, timeout, environment=None, *, drive=None, on_timeout=None):
    """Bind the desktop and kill-on-close job before the child can execute."""
    from ctypes import wintypes as w

    class Startup(ctypes.Structure):
        _fields_ = [
            ("size", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR),
            *[(name, w.DWORD) for name in (
                "x", "y", "width", "height", "cols", "rows", "fill", "flags")],
            ("show", w.WORD), ("reserved_bytes", w.WORD), ("reserved_data", ctypes.c_void_p),
            ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE),
        ]

    class Process(ctypes.Structure):
        _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]

    class JobCompletionPort(ctypes.Structure):
        _fields_ = [("key", ctypes.c_void_p), ("port", w.HANDLE)]

    class BasicJobLimits(ctypes.Structure):
        _fields_ = [
            ("process_time", ctypes.c_longlong), ("job_time", ctypes.c_longlong), ("flags", w.DWORD),
            ("min_working_set", ctypes.c_size_t), ("max_working_set", ctypes.c_size_t),
            ("active_processes", w.DWORD), ("affinity", ctypes.c_size_t),
            ("priority", w.DWORD), ("scheduling", w.DWORD),
        ]

    class JobLimits(ctypes.Structure):
        _fields_ = [
            ("basic", BasicJobLimits), ("io", ctypes.c_ulonglong * 6),
            ("process_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t),
            ("peak_process", ctypes.c_size_t), ("peak_job", ctypes.c_size_t),
        ]

    k = ctypes.WinDLL("kernel32", use_last_error=True)
    signatures = {
        "CreateProcessW": ([w.LPCWSTR, w.LPWSTR, ctypes.c_void_p, ctypes.c_void_p, w.BOOL,
                           w.DWORD, ctypes.c_void_p, w.LPCWSTR,
                           ctypes.POINTER(Startup), ctypes.POINTER(Process)], w.BOOL),
        "CreateJobObjectW": ([ctypes.c_void_p, w.LPCWSTR], w.HANDLE),
        "CreateIoCompletionPort": ([w.HANDLE, w.HANDLE, ctypes.c_size_t, w.DWORD], w.HANDLE),
        "GetQueuedCompletionStatus": ([w.HANDLE, ctypes.POINTER(w.DWORD), ctypes.POINTER(ctypes.c_size_t),
                                       ctypes.POINTER(ctypes.c_void_p), w.DWORD], w.BOOL),
        "SetInformationJobObject": ([w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD], w.BOOL),
        "AssignProcessToJobObject": ([w.HANDLE, w.HANDLE], w.BOOL),
        "ResumeThread": ([w.HANDLE], w.DWORD),
        "WaitForSingleObject": ([w.HANDLE, w.DWORD], w.DWORD),
        "GetExitCodeProcess": ([w.HANDLE, ctypes.POINTER(w.DWORD)], w.BOOL),
        "TerminateProcess": ([w.HANDLE, w.UINT], w.BOOL),
        "CloseHandle": ([w.HANDLE], w.BOOL),
    }
    for name, (arguments, result) in signatures.items():
        function = getattr(k, name)
        function.argtypes = arguments
        function.restype = result

    args = [str(item) for item in command]
    command_line = ctypes.create_unicode_buffer(subprocess.list2cmdline(args))
    environment_block = None if environment is None else ctypes.create_unicode_buffer(
        "\0".join(f"{key}={value}" for key, value in sorted(environment.items(), key=lambda pair: pair[0].upper()))
        + "\0\0"
    )
    information = Process()
    startup = Startup(size=ctypes.sizeof(Startup), desktop=desktop, flags=1, show=0)
    limits = JobLimits()
    limits.basic.flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    ui_restrictions = w.DWORD(JOB_OBJECT_UI_RESTRICTIONS)
    job = k.CreateJobObjectW(None, None)
    if not job:
        raise ctypes.WinError(ctypes.get_last_error())
    port = None
    started = time.perf_counter()
    try:
        port = k.CreateIoCompletionPort(ctypes.c_void_p(-1), None, 0, 1)
        if not port:
            raise ctypes.WinError(ctypes.get_last_error())
        connection = JobCompletionPort(1, port)
        if not k.SetInformationJobObject(job, 7, ctypes.byref(connection), ctypes.sizeof(connection)):
            raise ctypes.WinError(ctypes.get_last_error())
        if not k.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
            raise ctypes.WinError(ctypes.get_last_error())
        # JobObjectBasicUIRestrictions. Refuse to start even the probe if it
        # cannot be bound to all five restrictions.
        if not k.SetInformationJobObject(job, 4, ctypes.byref(ui_restrictions), ctypes.sizeof(ui_restrictions)):
            raise ctypes.WinError(ctypes.get_last_error())
        if not k.CreateProcessW(args[0], command_line, None, None, False,
                                subprocess.CREATE_NO_WINDOW | 0x400 | 4, environment_block, str(cwd),
                                ctypes.byref(startup), ctypes.byref(information)):
            raise ctypes.WinError(ctypes.get_last_error())
        if not k.AssignProcessToJobObject(job, information.process):
            error = ctypes.get_last_error()
            k.TerminateProcess(information.process, 1)
            raise ctypes.WinError(error)
        if k.ResumeThread(information.thread) == 0xFFFFFFFF:
            raise ctypes.WinError(ctypes.get_last_error())
        # Inno's outer uninstaller can exit before its child settles wrapper
        # cleanup. Keep the job alive until it reports zero active processes.
        deadline = started + timeout
        message, key, detail = w.DWORD(), ctypes.c_size_t(), ctypes.c_void_p()
        while True:
            remaining = max(0, int((deadline - time.perf_counter()) * 1000))
            if drive is not None and remaining:
                drive()
            if not k.GetQueuedCompletionStatus(port, ctypes.byref(message), ctypes.byref(key),
                                               ctypes.byref(detail), min(remaining, 50) if drive else remaining):
                error = ctypes.get_last_error()
                if error == 258 and drive is not None and time.perf_counter() < deadline:
                    continue
                if error == 258:
                    RUNS.append({"command": args, "elapsed_seconds": time.perf_counter() - started, "timed_out": True})
                    if on_timeout is not None:
                        on_timeout()
                    raise subprocess.TimeoutExpired(args, timeout)
                raise ctypes.WinError(error)
            if key.value == 1 and message.value == 4:  # JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO
                break
        code = w.DWORD()
        if not k.GetExitCodeProcess(information.process, ctypes.byref(code)):
            raise ctypes.WinError(ctypes.get_last_error())
        RUNS.append({"command": args, "elapsed_seconds": time.perf_counter() - started, "exit_code": code.value})
        return subprocess.CompletedProcess(args, code.value, b"", b"")
    finally:
        k.CloseHandle(job)
        if port:
            k.CloseHandle(port)
        if information.thread:
            k.CloseHandle(information.thread)
        if information.process:
            k.WaitForSingleObject(information.process, 5000)
            k.CloseHandle(information.process)


DESKTOP_PROBE = r"""
import ctypes
from ctypes import wintypes
from pathlib import Path
import sys
u = ctypes.WinDLL("user32", use_last_error=True)
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.GetCurrentThreadId.argtypes = []
k.GetCurrentThreadId.restype = wintypes.DWORD
u.GetThreadDesktop.argtypes = [wintypes.DWORD]
u.GetThreadDesktop.restype = wintypes.HANDLE
u.GetUserObjectInformationW.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p,
                                       wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
u.GetUserObjectInformationW.restype = wintypes.BOOL
name = ctypes.create_unicode_buffer(256)
used = wintypes.DWORD()
if not u.GetUserObjectInformationW(u.GetThreadDesktop(k.GetCurrentThreadId()), 2,
                                   name, ctypes.sizeof(name), ctypes.byref(used)):
    raise ctypes.WinError(ctypes.get_last_error())
if len(sys.argv) == 2:
    with Path(sys.argv[1]).open("x", encoding="utf-8") as output:
        output.write(name.value)
else:
    print(name.value)
"""


@contextlib.contextmanager
def uninstall_dialogs(desktop, captions):
    """Acknowledge dialogs only on this inert fixture's unshared desktop."""
    from ctypes import wintypes as w
    u = ctypes.WinDLL("user32", use_last_error=True)
    enumerate_window = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    signatures = {
        "OpenDesktopW": ([w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD], w.HANDLE),
        "CloseDesktop": ([w.HANDLE], w.BOOL),
        "EnumDesktopWindows": ([w.HANDLE, enumerate_window, w.LPARAM], w.BOOL),
        "GetWindowTextW": ([w.HWND, w.LPWSTR, ctypes.c_int], ctypes.c_int),
        "GetClassNameW": ([w.HWND, w.LPWSTR, ctypes.c_int], ctypes.c_int),
        "GetDlgItem": ([w.HWND, ctypes.c_int], w.HWND),
        "IsWindowVisible": ([w.HWND], w.BOOL),
        "PostMessageW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL),
    }
    for name, (arguments, result) in signatures.items():
        function = getattr(u, name)
        function.argtypes, function.restype = arguments, result
    handle = u.OpenDesktopW(desktop, 0, False, 0x0041)  # enumerate and read objects
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())

    @enumerate_window
    def acknowledge(window, _):
        if not u.IsWindowVisible(window):
            return True
        title = ctypes.create_unicode_buffer(256)
        kind = ctypes.create_unicode_buffer(64)
        u.GetWindowTextW(window, title, len(title))
        u.GetClassNameW(window, kind, len(kind))
        # Closing the window that asks what to remove cancels the removal.
        if title.value in {"AIRK setup leftovers", "Uninstall AIRK Service"}:
            if u.PostMessageW(window, 0x0010, 0, 0):  # WM_CLOSE
                captions.add(title.value)
        elif kind.value == "#32770" and title.value in {"AIRK Service Uninstall", "Uninstall", "Information", "Error", "Runtime Error"}:
            button = 6 if u.GetDlgItem(window, 6) else 1  # IDYES or IDOK
            control = u.GetDlgItem(window, button)
            if control and u.PostMessageW(window, 0x0111, button, control):  # WM_COMMAND
                captions.add(title.value)
            elif u.PostMessageW(window, 0x0010, 0, 0):  # WM_CLOSE
                captions.add(title.value)
        return True

    try:
        yield lambda: u.EnumDesktopWindows(handle, acknowledge, 0)
    finally:
        if not u.CloseDesktop(handle):
            raise ctypes.WinError(ctypes.get_last_error())


def run_installer(root, image, *arguments, visible=None, silent_dialogs=None, retry_wizard=None, observe_page=None):
    command = fixture_command(root, image, arguments, visible=visible is not None or retry_wizard is not None,
                              retry_wizard=retry_wizard is not None)
    dialogs = visible if visible is not None else silent_dialogs
    scratch = fixture_path(root, root / "scratch")
    scratch.mkdir(exist_ok=True)
    environment = {**os.environ, "TEMP": str(scratch), "TMP": str(scratch)}
    with private_desktop() as desktop:
        observation = fixture_path(root, root / (desktop + ".txt"))
        probe = run_on_desktop(
            [sys.executable, "-B", "-c", DESKTOP_PROBE, observation], desktop, root, 10, environment,
        )
        if probe.returncode != 0 or observation.read_text(encoding="utf-8") != desktop:
            raise RuntimeError("the child did not enter the private fixture desktop")
        if retry_wizard is not None:
            with drive_retry_wizard(root, desktop, retry_wizard, observe_page=observe_page) as (drive, snapshot):
                return run_on_desktop(command, desktop, root, 45, environment, drive=drive, on_timeout=snapshot)
        if dialogs is None:
            return run_on_desktop(command, desktop, root, 120, environment)
        with uninstall_dialogs(desktop, dialogs) as drive:
            return run_on_desktop(command, desktop, root, 30, environment, drive=drive)


def replace_routine(source, header, body):
    start = source.index(header)
    end = source.index("\nend;", start) + len("\nend;")
    return source[:start] + header + "\nbegin\n" + body + "\nend;" + source[end:]


def isolate_source(source, work, name):
    """Keep installer reads, writes and discovery inside the scenario."""
    if "'" in str(work) or "{" in str(work) or "}" in str(work):
        raise ValueError("fixture path cannot be encoded as an Inno constant")
    predecessor_app_id = "1A421FBD-1C33-47AD-9770-AE490F2737CF"
    source = source.replace(predecessor_app_id, str(uuid.uuid4()).upper())
    source = source.replace("[Setup]", "[Setup]\nUninstallable="+("yes" if name in ("uninstall-handoff", "uninstall-resume", "populated-reinstall", "uninstall-keep-flags", "uninstall-purge-flags", "uninstall-discover", "trim-scalar-placement-recovery") + LEFTOVER_REMOVALS else "no")+"\nCreateUninstallRegKey=no")
    source = source[:source.index("[Icons]")] + source[source.index("[Code]"):]
    source = source.replace("{localappdata}", str(work / "private"))
    source = source.replace("UsePreviousAppDir=yes", "UsePreviousAppDir=no").replace("ChangesEnvironment=yes", "ChangesEnvironment=no")
    source = re.sub(r"GetPreviousData\('(DataRoot|CacheRoot)', DefaultRoot\)", "DefaultRoot", source)
    source = replace_routine(source, "function OriginalUninstallRegistrationPresent: Boolean;",
                             "  Result := FileExists('" + str(work / "private/fixture-uninstall-registration") + "');")
    source = replace_routine(source, "function RetiredRegistrationMatches: Boolean;",
                             "  Result := (RetiredUninstaller <> '') and "
                             f"(ReadText('{work / 'private/fixture-retired-uninstaller'}') = RetiredUninstaller);")
    source = replace_routine(source, "function OrphanedRegistrationMatches(var OrphanProgram: String): Boolean;",
                             f"  OrphanProgram := ReadText('{work / 'private/fixture-orphaned-program'}');\n"
                             "  Result := (OrphanProgram <> '') and "
                             f"FileExists('{work / 'private/fixture-uninstall-registration'}');")
    source = replace_routine(source, "function RegisteredUninstallerPresent: Boolean;",
                             f"  Result := FileExists('{work / 'private/fixture-uninstall-registration'}');")
    source = replace_routine(source, "function DeleteRetiredRegistration: Boolean;",
                             f"  Result := DeleteFile('{work / 'private/fixture-uninstall-registration'}');")
    registered_program_read = (
        "  Result := RegQueryStringValue(HKCU, AppKey, "
        "'Inno Setup: App Path', RegisteredProgram) and\n"
    )
    if source.count(registered_program_read) != 1:
        raise ValueError("fixture source lost the registered program path lookup")
    source = source.replace(
        registered_program_read,
        f"  RegisteredProgram := ReadText('{work / 'private/fixture-uninstall-app-path'}');\n"
        "  Result := (RegisteredProgram <> '') and\n",
    )
    ambient_uninstall_query = (
        "  if not RegQueryStringValue(HKCU, AppKey, "
        "'Inno Setup: App Path', RegisteredProgram) or\n"
    )
    if source.count(ambient_uninstall_query) != 1:
        raise ValueError("fixture source lost the original removal program lookup")
    source = source.replace(
        ambient_uninstall_query,
        f"  RegisteredProgram := ReadText('{work / 'private/fixture-uninstall-app-path'}');\n"
        "  if (RegisteredProgram = '') or\n",
    )
    if name == "trim-scalar-placement-recovery":
        receipt = str(work / "private/fixture-previous-data.txt")
        for field, value in (("DataRoot", "ReviewedDataBase"), ("CacheRoot", "ReviewedCacheBase")):
            original = f"SetPreviousData(PreviousDataKey, '{field}', {value});"
            if source.count(original) != 1:
                raise ValueError("fixture source lost the reviewed previous-data write")
            source = source.replace(
                original,
                f"if not SaveStringToFile('{receipt}', Utf8Encode('{field}=' + {value} + #10), True) then "
                "RaiseException('Cannot retain previous-data evidence');",
            )
    else:
        source = replace_routine(source, "procedure RegisterPreviousData(PreviousDataKey: Integer);", "  Log('Fixture leaves uninstall registration untouched');")
    source = replace_routine(source, "function ReadUserPath(var HadValue: Boolean): String;", "  HadValue := False;\n  Result := '';")
    source = replace_routine(source, "procedure WriteUserPath(const Expected: String; ExpectedExists: Boolean;\n  const After: String; DeleteEmpty: Boolean);", "  RaiseException('Fixture attempted to write the real PATH');")
    source = replace_routine(source, "procedure RemoveAgentHooks;", "  Log('Fixture leaves agent configuration untouched');")
    if name == "uninstall-resume":
        source = add_hook_report_checks(source)
    source = replace_routine(source, "procedure RetireOrphanManagementShortcut(const OrphanProgram: String);", "  Log('Fixture leaves existing shortcuts untouched');")
    source = replace_routine(source, "procedure RetirePreviousManagementShortcut;", "  Log('Fixture leaves existing shortcuts untouched');")
    if predecessor_app_id in source or re.search(r"\b(?:HKCU|HKLM|GetPreviousData|SetPreviousData|Reg[A-Z]\w+)\b|\[Registry\]", source):
        raise ValueError("fixture source retains ambient registry access")
    return source


def add_install_step_probe(source, statements, *, variables="", helpers=""):
    """Insert an inert probe without replacing the existing event declarations."""
    opening = re.compile(
        r"^procedure CurStepChanged\(CurStep: TSetupStep\);\n"
        r"(?P<declarations>var\n(?:[ \t]+[^\n]*\n|\n)+)?begin\n",
        re.MULTILINE,
    )
    events = list(opening.finditer(source))
    if len(events) != 1:
        raise ValueError("fixture lost the unique CurStepChanged install event")
    event = events[0]
    end = source.find("\nend;", event.end())
    if end < 0 or "  if CurStep = ssPostInstall then begin\n" not in source[event.end():end]:
        raise ValueError("fixture lost the post-install step of CurStepChanged")
    declarations = source[event.start():event.end() - len("begin\n")]
    if variables:
        declarations += ("" if event["declarations"] else "var\n") + variables
    return source[:event.start()] + helpers + declarations + "begin\n" + statements + source[event.end():]


def add_hook_report_checks(source):
    """Exercise the production predicate with inert captured output."""
    checks = """procedure CheckHookRemovalReports;
var
  Output: TExecOutput;
begin
  SetArrayLength(Output.StdOut, 0);
  Output.Error := False;
  if HookRemovalComplete(0, Output) then RaiseException('Missing hook report accepted');
  SetArrayLength(Output.StdOut, 1);
  Output.StdOut[0] := '{"action":"remove-all","clients":[{"client":"claude","changed":false}],"schema":1}';
  if not HookRemovalComplete(0, Output) then RaiseException('Complete hook report refused');
  if HookRemovalComplete(1, Output) then RaiseException('Nonzero hook exit accepted');
  Output.Error := True;
  if HookRemovalComplete(0, Output) then RaiseException('Failed hook capture accepted');
  Output.Error := False;
  Output.StdOut[0] := '{"action":"remove-all","clients":[{"client":"claude","skipped":"fixture"}],"schema":1}';
  if HookRemovalComplete(0, Output) then RaiseException('Skipped hook entry accepted');
  Output.StdOut[0] := 'not a report';
  if HookRemovalComplete(0, Output) then RaiseException('Unrelated hook output accepted');
  Output.StdOut[0] := '{"action":"remove-all","clients":[';
  if HookRemovalComplete(0, Output) then RaiseException('Truncated hook report accepted');
  Output.StdOut[0] := '{"action":"remove-all","clients":[}';
  if HookRemovalComplete(0, Output) then RaiseException('Malformed closed hook report accepted');
  Output.StdOut[0] := '{"nested":{"action":"remove-all","clients":[],"schema":1}}';
  if HookRemovalComplete(0, Output) then RaiseException('Nested hook report accepted');
  Output.StdOut[0] := '{"schema":1,"action":"remove-all","clients":[]}';
  if not HookRemovalComplete(0, Output) then RaiseException('Insertion-ordered hook report refused');
  Output.StdOut[0] := '{"action":"remove-all","clients":[],"schema":1}';
  SetArrayLength(Output.StdOut, 2);
  Output.StdOut[1] := 'extra output';
  if HookRemovalComplete(0, Output) then RaiseException('Multiline hook output accepted');
end;

"""
    return add_install_step_probe(
        source, "  if CurStep = ssInstall then CheckHookRemovalReports;\n", helpers=checks,
    )


def replace_procedure(source, name, body):
    start = source.index("procedure " + name + ";")
    end = source.index("\nend;", start) + len("\nend;")
    return source[:start] + "procedure " + name + ";\nbegin\n" + body + "\nend;" + source[end:]


def populated_reinstall(work, program, install_args, original):
    """Drive the same installer through a populated predecessor refusal and owned removal."""
    previous = json.loads(original.read_bytes())
    locations = previous["locations"]
    index = fixture_path(work, Path(locations["data"]) / "old-index")
    record = fixture_path(work, Path(locations["state"]) / "old-record")
    source = work / "source.txt"
    foreign = work / "unrelated-registration.txt"
    canaries = {source: b"original source", foreign: b"foreign registration"}
    for file, contents in {index: b"predecessor index", record: b"predecessor record", **canaries}.items():
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(contents)
    cli = program / "bin/airk.exe"
    service = program / "service/airksvc.exe"
    installed_images = (cli.read_bytes(), service.read_bytes())
    before_prepare = set((work / "private").rglob("observed-prepare.json"))
    before_plans = set((work / "private").rglob("*"))
    install_args = [argument for argument in install_args if not argument.startswith("/LOG=")]
    refused = run_installer(work, work / "fixture.exe", *install_args, "/ACKNOWLEDGE-RESET",
                            f"/LOG={work / 'populated-refusal.log'}")
    if refused.returncode == 0 or set((work / "private").rglob("*")) != before_plans:
        raise AssertionError("populated predecessor did not block same-build setup, or its review left files")
    if "clean_break_uninstall_required:" not in (work / "populated-refusal.log").read_text(encoding="utf-8"):
        raise AssertionError("unexpected populated-predecessor diagnosis")
    if set((work / "private").rglob("observed-prepare.json")) != before_prepare:
        raise AssertionError("populated-predecessor refusal executed native prepare")
    if installed_images != (cli.read_bytes(), service.read_bytes()) or not index.is_file() or not record.is_file():
        raise AssertionError("refused replacement changed the predecessor")

    installed_uninstaller, = program.glob("unins*.exe")
    removal = {
        **previous,
        "kind": "uninstall",
        "operation_id": uuid.uuid4().hex,
        "acknowledgements": {"predecessor_removal": False, "index_reset": True},
        "options": {"login_startup": False, "start": False, "delete_indexes": "purge"},
    }
    request = work / "private/populated-removal.json"
    raw = (json.dumps(removal, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")
    request.write_bytes(raw)
    removed = run_installer(work, installed_uninstaller, f"/AIRKOPERATION={request}",
                            f"/LOG={work / 'populated-removal.log'}")
    if removed.returncode != 0 or index.exists() or record.exists() or service.exists():
        raise AssertionError("original uninstall did not retire fixture state and payload")
    if request.with_name("observed-complete.json").read_bytes() != raw:
        raise AssertionError("original uninstaller substituted the purge request")
    outcomes = list((work / "private").rglob("wrapper-outcome.txt"))
    if not any(path.read_bytes().splitlines()[:1] == [b"complete"] and
               hashlib.sha256(raw).hexdigest() in path.read_text(encoding="utf-8") for path in outcomes):
        raise AssertionError("wrapper removal did not settle the original operation")

    # Native removal has settled. A lingering wrapper registration must still
    # block another install before prepare.
    pending = work / "private/fixture-uninstall-registration"
    pending.write_text("original wrapper registration", encoding="utf-8")
    before_prepare = set((work / "private").rglob("observed-prepare.json"))
    blocked = run_installer(work, work / "fixture.exe", *install_args, f"/LOG={work / 'pending-registration.log'}")
    if blocked.returncode == 0 or set((work / "private").rglob("observed-prepare.json")) != before_prepare:
        raise AssertionError("pending outer removal registration allowed placement")
    if "Finish the original Windows uninstall" not in (work / "pending-registration.log").read_text(encoding="utf-8"):
        raise AssertionError("pending outer removal registration was not disclosed")
    pending.unlink()

    reinstalled = run_installer(work, work / "fixture.exe", *install_args,
                                f"/LOG={work / 'populated-successor.log'}")
    if reinstalled.returncode != 0:
        raise AssertionError(f"fresh replacement failed with {reinstalled.returncode}")
    if installed_images != (cli.read_bytes(), service.read_bytes()):
        raise AssertionError("replacement did not use the exact same installed images")
    if index.exists() or record.exists() or any(file.read_bytes() != data for file, data in canaries.items()):
        raise AssertionError("fresh setup replayed old state or changed a foreign file")
    successor, = [
        json.loads(path.read_bytes())
        for path in (work / "private").rglob("observed-complete.json")
        if path not in (original, request.with_name("observed-complete.json"))
    ]
    if successor["operation_id"] == previous["operation_id"] or successor["locations"]["program"] != locations["program"]:
        raise AssertionError("successor changed program placement or replayed the predecessor setup")
    if any(successor["locations"][role] == locations[role] for role in ("data", "state", "cache", "logs")):
        raise AssertionError("fresh setup reused the retired installation's storage")
    if successor["payload_inventory_sha256"] != previous["payload_inventory_sha256"]:
        raise AssertionError("replacement changed the payload inventory")
    if len(list(program.glob("unins*.exe"))) != 1:
        raise AssertionError("replacement left another uninstaller")
    return {"predecessor_operation": previous["operation_id"], "removal_operation": removal["operation_id"],
            "successor_operation": successor["operation_id"], "same_payload": True,
            "source_and_foreign_sha256": [hashlib.sha256(value).hexdigest() for value in canaries.values()]}


def removal_folders(work):
    return {path for path in (work / "private").glob("airk-setup-recovery-*") if path.is_dir()}


@contextlib.contextmanager
def in_use(path):
    """Another program has the file open and shares it with nobody."""
    from ctypes import wintypes as w
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
    k.CreateFileW.restype = w.HANDLE
    k.CloseHandle.argtypes = [w.HANDLE]
    handle = k.CreateFileW(str(path), 0x80000000, 0, None, 3, 0, None)
    if handle == w.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        yield
    finally:
        k.CloseHandle(handle)


def refused_removals(work, program, uninstaller):
    """A new removal that did not start deletes what it wrote and nothing else."""
    private = work / "private"
    before = removal_folders(work)
    nothing = "AIRK was not removed and nothing was changed."
    foreign = "not from AIRK"
    fresh, plant, canary = (private / name for name in ("refuse-fresh-removal", "plant-foreign", "linked-canary.txt"))
    canary.write_text(foreign, encoding="utf-8")

    def refuse(name, **dialogs):
        log = work / f"refused-{name}.log"
        result = run_installer(work, uninstaller, f"/LOG={log}", **dialogs)
        if result.returncode == 0 or not uninstaller.is_file() or not (program / "bin/airk.exe").is_file():
            raise AssertionError(f"the refused removal ({name}) did not stop before it removed files")
        text = log.read_text(encoding="utf-8")
        if "You can delete it." in text:
            raise AssertionError(f"the refused removal ({name}) recommends a deletion that nothing proves safe")
        return result.returncode, text, removal_folders(work) - before

    def kept(folder):
        return (f" AIRK could not identify or delete everything in its temporary folder {folder}, "
                "so it kept the folder. Check what is in it before you delete it.")

    def files(folder):
        return {path.relative_to(folder).as_posix(): path.read_text(encoding="utf-8")
                for path in folder.rglob("*") if path.is_file()}

    # Windows deletes the data streams of an empty folder with it.
    streams = {
        "file stream": lambda child: f"{child}/operation-preview.json",
        "folder stream": lambda child: child,
        "own folder stream": lambda child: "",
    }

    def stream(folder, name):
        return Path(f"{folder / name}:note").read_text(encoding="utf-8")

    inventory = program / "payload-inventory.json"
    service = program / "service/airksvc.exe"
    installed = {path: path.read_bytes() for path in (inventory, service)}
    codes = []
    for path in installed:
        # A missing service program first makes the uninstaller look for a saved removal.
        path.unlink() if path == inventory else path.write_bytes(b"changed")
        code, text, left = refuse("damaged-" + path.stem)
        path.write_bytes(installed[path])
        codes.append(code)
        if nothing not in text or str(path) not in text or "choose Repair" not in text or left:
            raise AssertionError(f"the removal did not name {path.name} with its repair: {left}")
        # The file may be intact, so the advice is to try again and not to repair or move it.
        with in_use(path):
            code, text, left = refuse("in-use-" + path.stem)
        codes.append(code)
        message = re.search(re.escape(f"{nothing} AIRK could not read this program file: {path} (") + r"[^\r\n]+?" + re.escape(
            "). Close any program using the file and check that you can read it. Then try removing AIRK again."), text)
        if message is None or "choose Repair" in text or "another folder" in text or path.read_bytes() != installed[path] or left:
            raise AssertionError(f"the removal did not ask to try {path.name} again: {left}")

    lock = private / "reject-wrapper-lock"
    lock.write_text("another uninstall", encoding="utf-8")
    code, text, left = refuse("before-native")
    lock.unlink()
    codes.append(code)
    if "installation_in_progress" not in text or left:
        raise AssertionError(f"a removal refused before its native call kept a copy: {left}")

    fresh.write_text("plain", encoding="utf-8")
    code, text, left = refuse("not-started")
    codes.append(code)
    if "Close VS Code first." not in text or "temporary folder" in text or "/AIRKOPERATION=" in text or left:
        raise AssertionError(f"a removal that did not start kept a copy or offered to continue: {left}")
    fresh.write_text("names folder", encoding="utf-8")
    code, text, left = refuse("named-folder")
    codes.append(code)
    if nothing + " AIRK could not prepare the removal." not in text or left:
        raise AssertionError("the refusal points into the folder that was deleted")

    # Entries of another program stay, with its bytes. All of AIRK's own go.
    fresh.write_text("plain", encoding="utf-8")
    cases = {
        "files": lambda child: {"notes.txt", f"{child}/notes.txt", f"{child}/mine/inner.txt"},
        "hard links": lambda child: {"linked.txt", f"{child}/payload-inventory.json"},
        "replaced file": lambda child: {f"{child}/operation-preview.json", f"{child}/moved.json"},
        "changed file": lambda child: {f"{child}/operation-preview.json"},
        "replaced folder": lambda child: {"recovery-projection/operation-request.json"},
        "file stream": lambda child: {f"{child}/operation-preview.json"},
        "folder stream": lambda child: set(),
        "own folder stream": lambda child: set(),
    }
    observed = {}
    for case, expected in cases.items():
        plant.write_text(case, encoding="utf-8")
        code, text, left = refuse("foreign-" + case.replace(" ", "-"))
        codes.append(code)
        folder, = left or [None]
        if folder is None:
            raise AssertionError(f"the refused removal deleted another program's entries ({case})")
        child, = {path.name for path in folder.glob("airk-setup-*") if path.is_dir()} or {"airk-setup-"}
        remaining = files(folder)
        observed[case] = sorted(name.replace(child, "airk-setup-<id>") for name in remaining)
        allowed = expected(child)
        if case == "replaced folder":
            # The moved folder keeps its files: they no longer stand where AIRK wrote them.
            allowed |= {name for name in remaining if name.startswith("moved-projection/")}
        if set(remaining) != allowed:
            raise AssertionError(f"the refused removal ({case}) left {sorted(remaining)}, not {sorted(allowed)}")
        for name, contents in remaining.items():
            if "moved" not in name and case != "file stream" and contents != foreign:
                raise AssertionError(f"the refused removal ({case}) changed {name}")
        if case in streams and stream(folder, streams[case](child)) != foreign:
            raise AssertionError(f"the refused removal ({case}) changed the stream of another program")
        if canary.read_text(encoding="utf-8") != foreign:
            raise AssertionError("the refused removal changed a file outside its folder")
        if "Close VS Code first." + kept(folder) not in text:
            raise AssertionError(f"the refusal ({case}) does not name the folder that stayed")
        shutil.rmtree(folder)
    fresh.unlink()

    # A person closes the choice window. Nothing was asked of native removal.
    for case in ("", "files\nhard links\nreplaced file", *streams):
        plant.write_text(case, encoding="utf-8")
        captions = set()
        code, text, left = refuse("cancelled-" + ("plain" if not case else case.replace(" ", "-") if case in streams else "foreign"),
                                  visible=captions)
        if "Uninstall AIRK Service" not in captions:
            raise AssertionError(f"the choice window was not cancelled: {sorted(captions)}")
        if not case:
            if left:
                raise AssertionError(f"a cancelled removal kept its copy: {files(*left)}")
            continue
        folder, = left or [None]
        if folder is None:
            raise AssertionError("a cancelled removal deleted another program's entries")
        child, = {path.name for path in folder.glob("airk-setup-*") if path.is_dir()} or {"airk-setup-"}
        remaining = files(folder)
        if case in streams and stream(folder, streams[case](child)) != foreign:
            raise AssertionError(f"the cancelled removal ({case}) changed the stream of another program")
        if set(remaining) != {name for item in case.splitlines() for name in cases[item](child)}:
            raise AssertionError(f"the cancelled removal left {sorted(remaining)}")
        if kept(folder).strip() not in text or canary.read_text(encoding="utf-8") != foreign:
            raise AssertionError("the cancelled removal did not record the folder that it kept")
        observed["cancelled" + (f" {case}" if case in streams else "")] = sorted(name.replace(child, "airk-setup-<id>") for name in remaining)
        shutil.rmtree(folder)
    plant.unlink()
    canary.unlink()
    # The service program is checked before Inno starts, with its own code.
    if len(set(codes[:1] + codes[2:])) != 1 or not all(codes):
        raise AssertionError(f"the exit code of a refusal depends on its cleanup: {codes}")
    return {"refused_removals": codes, "kept_foreign_entries": observed}


def uninstall_flag_journey(work, program, purge):
    uninstaller, = program.glob("unins*.exe")
    locations = json.loads((work / "private/fixture-installed-request.json").read_bytes())["locations"]
    index = fixture_path(work, Path(locations["data"]) / "old-index")
    state = fixture_path(work, Path(locations["state"]) / "old-record")
    source = work / "source.txt"
    canaries = {index: "predecessor index", state: "predecessor record", source: "source"}
    for path, contents in canaries.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents, encoding="utf-8")
    flag_pairs = []
    refusals = {}
    folders = removal_folders(work)
    if not purge:
        for flag in ("/PURGE=1", "/ACKNOWLEDGE-RESET=1"):
            log = work / (flag[1:].split("=")[0] + ".log")
            result = run_installer(work, uninstaller, flag, f"/LOG={log}")
            if result.returncode == 0 or not uninstaller.is_file():
                raise AssertionError(f"uninstall accepted {flag} without its other flag")
            if "Pass both /PURGE=1 and /ACKNOWLEDGE-RESET=1" not in log.read_text(encoding="utf-8"):
                raise AssertionError(f"uninstall did not explain why it refused {flag}")
            if any(path.read_text(encoding="utf-8") != contents for path, contents in canaries.items()):
                raise AssertionError(f"uninstall changed fixture data with {flag} alone")
            flag_pairs.append({"flags": [flag], "outcome": "refused"})
        if removal_folders(work) != folders:
            raise AssertionError("a refused flag left a recovery folder")
        refusals = refused_removals(work, program, uninstaller)
    flags = ["/PURGE=1", "/ACKNOWLEDGE-RESET=1"] if purge else []
    result = run_installer(work, uninstaller, *flags, f"/LOG={work / 'uninstall-flags.log'}")
    if result.returncode != 0 or (program / "service/airksvc.exe").exists():
        raise AssertionError("consistent uninstall flags did not remove the fixture program")
    observed = [
        request for path in (work / "private").rglob("observed-complete.json")
        if (request := json.loads(path.read_bytes()))["kind"] == "uninstall"
    ]
    request, = observed
    deletion = "purge" if purge else "keep"
    if request["locations"] != locations:
        raise AssertionError("uninstall did not use the verified installed locations")
    if request["options"]["delete_indexes"] != deletion or request["acknowledgements"]["index_reset"] != purge:
        raise AssertionError("uninstall did not bind the selected deletion scope to the native request")
    for path, contents in canaries.items():
        if purge and path != source:
            if path.exists():
                raise AssertionError("confirmed purge preserved fixture state")
        elif path.read_text(encoding="utf-8") != contents:
            raise AssertionError("uninstall changed kept data or the source")
    return {"silent_uninstall_cases": flag_pairs + [{"flags": flags, "outcome": deletion}], **refusals}


def uninstall_discovery_journey(work, program, original):
    """Resume an admitted purge without recovery flags or an installed service image."""
    uninstaller, = program.glob("unins*.exe")
    service = program / "service/airksvc.exe"
    private = work / "private"
    locations = json.loads(original.read_bytes())["locations"]
    index = fixture_path(work, Path(locations["data"]) / "old-index")
    state = fixture_path(work, Path(locations["state"]) / "old-record")
    for path, text in ((index, "predecessor index"), (state, "predecessor record")):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    source = work / "source.txt"
    source.write_text("source", encoding="utf-8")

    hold = private / "interrupt-uninstall"
    hold.write_text("hold the admitted purge", encoding="utf-8")
    interrupted = run_installer(
        work, uninstaller, "/PURGE=1", "/ACKNOWLEDGE-RESET=1", f"/LOG={work / 'interrupted.log'}",
    )
    if interrupted.returncode == 0 or not uninstaller.is_file() or not service.is_file():
        raise AssertionError("fixture purge did not stop after admission")
    saved = fixture_path(work, Path((private / "fixture-active-request.txt").read_text(encoding="utf-8")))
    raw = saved.read_bytes()
    removal = json.loads(raw)
    if removal["kind"] != "uninstall" or removal["options"]["delete_indexes"] != "purge":
        raise AssertionError("interrupted uninstall did not retain its admitted purge")
    if not index.is_file() or not state.is_file():
        raise AssertionError("the interruption changed data before the retry")
    if not (saved.parent.parent / "airk-setup.exe").is_file():
        raise AssertionError("an admitted removal lost the program copy that continues it")
    hold.unlink()

    conflict_log = work / "different-choice.log"
    conflict = run_installer(work, uninstaller, f"/LOG={conflict_log}")
    if conflict.returncode == 0 or "The active uninstall has a different deletion choice" not in conflict_log.read_text(encoding="utf-8"):
        raise AssertionError("a Keep retry with the image present did not disclose the admitted purge")
    if not service.is_file() or not index.is_file() or not state.is_file():
        raise AssertionError("the different deletion choice changed the fixture")
    named, = set(re.findall(r"exact request at (.+)\.", conflict_log.read_text(encoding="utf-8")))
    if fixture_path(work, Path(named)).read_bytes() != raw:
        raise AssertionError("the refusal names a saved request that is not there")

    service.unlink()
    (program / "payload-inventory.json").unlink()
    resumed = run_installer(work, uninstaller, f"/LOG={work / 'discovered.log'}")
    if resumed.returncode != 0 or uninstaller.exists() or (program / "bin/airk.exe").exists():
        raise AssertionError("parameterless discovery did not finish removing the fixture program")
    projection, = private.rglob("recovery-inno-removal-request.txt")
    if Path(projection.read_text(encoding="utf-8")) != saved:
        raise AssertionError("parameterless discovery pointed to a different saved request")
    provisional = json.loads(projection.with_name("operation-preview.json").read_bytes())
    if provisional["options"]["delete_indexes"] != "keep" or provisional["operation_id"] == removal["operation_id"]:
        raise AssertionError("the retry did not exercise discovery from a fresh Keep request")
    if saved.with_name("observed-complete.json").read_bytes() != raw:
        raise AssertionError("parameterless discovery substituted its provisional choice for the saved purge")
    if saved.with_name("observed-program-cleanup.json").read_bytes() != raw:
        raise AssertionError("parameterless discovery did not finish the admitted purge")
    if index.exists() or state.exists() or source.read_text(encoding="utf-8") != "source":
        raise AssertionError("parameterless discovery failed to purge only the saved scope")
    outcomes = [path.read_text(encoding="utf-8") for path in private.rglob("wrapper-outcome.txt")]
    if "complete\noperation_sha256=" + hashlib.sha256(raw).hexdigest() + "\n" not in outcomes:
        raise AssertionError("parameterless discovery did not report the original completed purge")
    return {"discovered_operation": removal["operation_id"], "saved_deletion": "purge"}


def setup_choices_journey(work, program, install_args):
    """A caller reviews, then approves; only the approved action may place files."""
    private = work / "private"
    offered = private / "fixture-action.txt"
    winner = private / "fixture-winner.txt"
    guarded = private / "AIRK Service"
    registered = private / "fixture-uninstall-app-path"
    registration = private / "fixture-uninstall-registration"

    def attempt(label, *choices, target=None):
        delivered = target or work / f"result \u00e9 {label}.json"
        log = work / (label + ".log")
        result = run_installer(work, work / "fixture.exe", *install_args, *choices,
                               "/AIRKRESULT=" + str(delivered), "/LOG=" + str(log))
        text = log.read_text(encoding="utf-8", errors="strict")
        for temporary in re.findall(r"Created temporary directory: (.+)", text):
            if Path(temporary.strip()).exists():
                raise AssertionError(label + " left the installer's temporary folder")
        if list(work.glob("*.partial")):
            raise AssertionError(label + " left a partial result")
        return result.returncode, text, delivered.read_text(encoding="utf-8") if delivered.exists() else None

    def expect(label, observed, code, *result, contains=""):
        found, text, delivered = observed
        fields = json.loads(delivered) if delivered else {}
        if (found, fields.get("state"), fields.get("action")) != (code, *result) or contains not in text:
            raise AssertionError(f"{label}: exit {found}, result {delivered}; {text[-2000:]}")

    def unchanged(label, before):
        if program.exists() or guarded.exists():
            raise AssertionError(label + " changed the installation")
        left = set(private.rglob("*")) - before
        if left:
            raise AssertionError(f"{label} left files: {sorted(map(str, left))[:5]}")

    for label, choices, action, code, result, contains in (
        ("review", ["/AIRKREVIEW=1"], None, 0, ("reviewed", "install"), "Nothing was changed"),
        ("changed", ["/AIRKAPPROVE=upgrade"], "install", 1, ("reviewed", "install"),
         "setup_action_changed: you approved upgrade, but setup now offers install"),
        ("reuse", [], "reuse", 0, ("reviewed", "reuse"), "passed its check. Nothing was changed."),
    ):
        if action is not None:
            offered.write_text(action, encoding="utf-8")
        if action == "reuse":
            registered.write_text(str(program), encoding="utf-8")
            registration.touch()
        before = set(private.rglob("*"))
        observed = attempt(label, *choices)
        observed = (min(observed[0], 1), *observed[1:])
        expect(label, observed, code, *result, contains=contains)
        unchanged(label, before)

    # Native setup finished its review, and Setup itself then stopped. The
    # caller must not get that review as the result of this run.
    offered.write_text("unknown action", encoding="utf-8")
    registered.unlink()
    registration.unlink()
    before = set(private.rglob("*"))
    observed = attempt("stopped review", "/AIRKREVIEW=1")
    expect("stopped review", observed, 7, "failed", "", contains="Invalid native AIRK setup action.")
    unchanged("stopped review", before)

    offered.write_text("install", encoding="utf-8")
    for label, refusal, code, result in (
        ("another installer won", "setup_already_current: another installer already set up AIRK. Nothing was changed.",
         0, ("reviewed", "reuse")),
        ("stale review", "setup_review_changed: review setup again", 1, ("failed", "")),
    ):
        winner.write_text(refusal, encoding="utf-8")
        before = set(private.rglob("*"))
        observed = attempt(label, "/AIRKAPPROVE=install")
        observed = (min(observed[0], 1), *observed[1:])
        expect(label, observed, code, *result, contains=refusal.removeprefix("setup_already_current: "))
        unchanged(label, before)
    winner.unlink()

    before = set(private.rglob("*"))
    taken = work / "taken.json"
    taken.write_text("the caller file", encoding="utf-8")
    code, text, kept = attempt("occupied", "/AIRKAPPROVE=install", target=taken)
    if code == 0 or kept != "the caller file" or "/AIRKRESULT needs a new file name" not in text:
        raise AssertionError(f"an occupied result was not refused: {code} {kept}")
    unchanged("occupied", before)

    occupied = work / "occupied later.json"
    (private / "fixture-occupy.txt").write_text(str(occupied), encoding="utf-8")
    code, text, kept = attempt("undelivered", "/AIRKAPPROVE=install", target=occupied)
    if code != 13 or kept != "the caller file" or "its result could not be written" not in text:
        raise AssertionError(f"an undelivered result was not reported: {code} {kept}")
    if len(list(private.rglob("native-completed"))) != 1:
        raise AssertionError("setup itself did not finish")
    (private / "fixture-occupy.txt").unlink()

    registration.touch()
    earlier = set(private.rglob("observed-prepare.json"))
    offered.write_text("reuse", encoding="utf-8")
    expect("repair", attempt("repair", "/AIRKAPPROVE=repair"), 0, "complete", "install")
    prepared, = set(private.rglob("observed-prepare.json")) - earlier
    if json.loads(prepared.read_bytes())["kind"] != "repair":
        raise AssertionError("the approved repair used another operation kind")
    return {"name": "setup-choices", "exit": 0, "review_changed_nothing": True}


def long_profile_journey(work, program, install_args):
    """A profile folder so long that Setup's own files pass 259 characters."""
    private = work / "private"
    deepest = private / ("airk-setup-recovery-" + "0" * 32) / ("airk-setup-" + "0" * 32)
    if len(str(deepest)) < 220 or len(str(deepest / "recovery-matching-inno-request.txt")) < 260:
        raise AssertionError("the fixture profile is not long enough")
    before = set(private.rglob("*"))
    for label, choice, state in (("review", "/AIRKREVIEW=1", "reviewed"), ("install", "/AIRKAPPROVE=install", "complete")):
        delivered, log = work / (label + ".json"), work / (label + ".log")
        result = run_installer(work, work / "fixture.exe", *install_args, choice,
                               "/AIRKRESULT=" + str(delivered), "/LOG=" + str(log))
        fields = json.loads(delivered.read_bytes()) if delivered.exists() else {}
        if (result.returncode, fields.get("state"), fields.get("action")) != (0, state, "install"):
            raise AssertionError(f"{label}: exit {result.returncode}, result {fields}; {log.read_text(encoding='utf-8')[-2000:]}")
        if label == "review" and set(private.rglob("*")) != before:
            raise AssertionError("the review left files in the long profile")
    if not (program / "service/airksvc.exe").is_file():
        raise AssertionError("the installation placed nothing")
    return {"name": "long-profile", "exit": 0, "deepest_folder": len(str(deepest))}


def kept_data_journey(work, program):
    """Setup shows and uses the native choice of kept folders, or the folders it was given."""
    private = work / "private"
    kept = work / "kept \u00e9"
    other = work / "separate folders"
    # A path is no choice of another folder, whatever its name contains.
    option = work / "a --review-cache-base folder"
    fixture = private / "fixture-kept-data.txt"

    def attempt(label, storage, *choices):
        # Setup says after the installation whether AIRK accepted the new indexes.
        outcome = "reindex_refused\n" if label == "kept-refused" else ""
        fixture.write_text(f"{storage}\n{kept}\n{outcome}", encoding="utf-8")
        before = set(private.rglob("phase-events.txt"))
        log = work / (label + ".log")
        result = run_installer(work, work / "fixture.exe", "/DIR=" + str(program), *choices, "/LOG=" + str(log))
        events = [path for path in private.rglob("phase-events.txt") if path not in before]
        return result.returncode, log.read_text(encoding="utf-8"), events

    def choose(data, cache):
        return "/DATA=" + str(data), "/CACHE=" + str(cache)

    code, text, events = attempt("refused", "refused")
    if code == 0 or "kept_data_unverified: inert kept data refusal" not in text or program.exists():
        raise AssertionError(f"setup went on without the kept data: {code} {text[-2000:]}")
    for label, storage, choices, reviews, finish in (
        ("kept", "kept", (), 1, INDEX_FINISH["true"]),
        ("kept-reindex", "kept_reindex", (), 1, INDEX_FINISH["reindex"]),
        ("kept-refused", "kept_reindex", (), 1, INDEX_FINISH["reindex_refused"]),
        ("kept-named", "kept", choose(kept, kept), 1, INDEX_FINISH["true"]),
        ("separate", "kept", choose(other, other), 2, "Add a folder to index in AIRK Management"),
        ("separate-cache", "kept", choose(kept, other), 2, "Add a folder to index in AIRK Management"),
        ("other-version", "other-version", (), 2, "Add a folder to index in AIRK Management"),
        ("other-version-data", "other-version", choose(other, other)[:1], 2, "Add a folder to index in AIRK Management"),
        ("option-in-path", "other-version", choose(option, option)[:1], 2, "Add a folder to index in AIRK Management"),
        ("separate-after-refusal", "refused", choose(other, other), 2, "Add a folder to index in AIRK Management"),
    ):
        code, text, events = attempt(label, storage, *choices)
        if code or finish not in text:
            raise AssertionError(f"{label}: exit {code}, expected {finish!r}; {text[-3000:]}")
        prepared, = [path for path in events if path.with_name("observed-prepare.json").exists()]
        actions = prepared.read_text(encoding="utf-8").splitlines()
        plans = [action for action in actions if "--plan" in action]
        if len(plans) != reviews:
            raise AssertionError(f"{label}: expected {reviews} reviews: {actions}")
        locations = json.loads(prepared.with_name("observed-prepare.json").read_bytes())["locations"]
        # Setup must know which of the folders on its page nobody chose.
        unchosen = {0: "data,state,cache,logs", 1: "cache,logs", 2: None}[len(choices)]
        for action in plans[1:] + [action for action in actions if "--confirm-review" in action or "--prepare" in action]:
            named = re.search(r"--review-unchosen-bases (\S+)", action)
            if (named and named[1]) != unchosen:
                raise AssertionError(f"{label}: expected unchosen bases {unchosen}: {action}")
        bases = [kept, kept] if reviews == 1 else [Path(choice.split("=", 1)[1]) for choice in choices]
        bases += [private / "AIRK Service"] * (2 - len(bases))
        for role, base in zip(("data", "state", "cache", "logs"), (bases[0], bases[0], bases[1], bases[1])):
            if not Path(locations[role]).is_relative_to(base / "trim"):
                raise AssertionError(f"{label}: {role} is at {locations[role]}, not below {base}")
            if ("6c" * 16 in locations[role]) != (reviews == 1):
                raise AssertionError(f"{label}: {role} mixes kept and new storage: {locations[role]}")
            for action in actions:
                if "--prepare" in action and f"--review-{role}-base {base}" not in action:
                    raise AssertionError(f"{label}: prepare did not receive the reviewed {role} base")
    # The settled uninstall of a release before 1.9 is archived without consent.
    fixture.unlink()
    settled = private / "fixture-settled-predecessor.txt"
    settled.write_text("present", encoding="utf-8")
    for label, choices in (("settled", ()), ("settled-consent", ("/ACKNOWLEDGE-RESET=1",))):
        before = set(private.rglob("phase-events.txt"))
        log = work / (label + ".log")
        result = run_installer(work, work / "fixture.exe", "/DIR=" + str(program), *choices, "/LOG=" + str(log))
        text = log.read_text(encoding="utf-8")
        if result.returncode or "Add a folder to index in AIRK Management" not in text:
            raise AssertionError(f"{label}: exit {result.returncode}; {text[-3000:]}")
        events = [path for path in private.rglob("phase-events.txt") if path not in before]
        actions, = [lines for path in events if "--prepare" in (lines := path.read_text(encoding="utf-8"))]
        order = [actions.find(step) for step in ("--plan", "--confirm-review", "--retire-predecessor", "--prepare")]
        if -1 in order or order != sorted(order) or actions.count("--retire-predecessor") != 1:
            raise AssertionError(f"{label}: unexpected order of the native steps: {actions}")
    return {"name": "kept-data", "exit": 0}


def upgrade_index_outcomes(work, program):
    """Close an in-place upgrade after native setup consumes operation.json."""
    private = work / "private"
    (private / "fixture-action.txt").write_text("upgrade", encoding="utf-8")
    (private / "fixture-uninstall-registration").touch()
    (private / "fixture-uninstall-app-path").write_text(str(program), encoding="utf-8")
    program.mkdir()
    (program / "earlier-installation.txt").write_text("Inert earlier installation", encoding="utf-8")
    mixed = (
        'AIRK cannot rebuild the index of "Missing" because its stored index folder is missing. After Setup, open AIRK Management, remove the folder, then add it again with a new name.',
        INDEX_FINISH["reindex"] + ' Indexes: "Queued".',
        'AIRK has not indexed this folder yet: "First scan". Open it in AIRK Management to see why.',
    )
    cases = [(outcome, outcome, (finish,)) for outcome, finish in INDEX_FINISH.items()]
    cases.append(("mixed", "reindex_refused", mixed))
    summary_input = private / "fixture-upgrade-index-summary.txt"
    for label, outcome, finish_lines in cases:
        captions = set()
        before = set(private.rglob("observed-prepare.json"))
        if label == "mixed":
            summary_input.write_text("\n".join(finish_lines) + "\n", encoding="utf-8")
        (private / "fixture-upgrade-index-outcome.txt").write_text(outcome, encoding="utf-8")
        result_file = work / (label + ".json")
        log = work / (label + ".log")
        result = run_installer(
            work, work / "fixture.exe", f"/DIR={program}", "/AIRKAPPROVE=upgrade",
            f"/AIRKRESULT={result_file}", f"/LOG={log}", silent_dialogs=captions,
        )
        prepared, = set(private.rglob("observed-prepare.json")) - before
        folder = prepared.parent
        retained = folder / "operation-request.json"
        request = retained.read_bytes()
        if (folder / "operation.json").exists() or request != prepared.read_bytes():
            raise AssertionError("native completion did not consume the admission name and retain its exact request")
        if json.loads(request)["kind"] != "upgrade" or not (folder / "native-completed").is_file():
            raise AssertionError("the fixture did not complete an in-place upgrade")
        text = log.read_text(encoding="utf-8")
        if result.returncode or any(line not in text for line in finish_lines):
            raise AssertionError(f"{label}: exit {result.returncode}, expected {finish_lines!r}; {text[-3000:]}")
        if captions != {"AIRK setup leftovers"} or (
            f"fixture leftovers memo: {LEFTOVER_SUMMARY}" not in text
            or "fixture Open full report points to an existing file" not in text
        ):
            raise AssertionError("the finished upgrade did not display the temporary notice and its report button")
        receipt = "complete\noperation_sha256=" + hashlib.sha256(request).hexdigest() + "\n"
        if (folder.parent / "wrapper-outcome.txt").read_text(encoding="utf-8") != receipt:
            raise AssertionError("the wrapper did not record completion against the retained request")
        projection = folder.parent / "recovery-projection"
        if (projection / "operation-request.json").read_bytes() != request or (
            projection / "recovery-keeps-indexes.txt"
        ).read_text(encoding="utf-8") != outcome:
            raise AssertionError("the finish page did not use the completed operation's index outcome")
        if (folder / "observed-seal.json").read_bytes() != request:
            raise AssertionError("sealing used a different request")
        if json.loads(result_file.read_bytes())["state"] != "complete":
            raise AssertionError("the caller did not receive the completed result")
    summary_input.unlink()
    # If sealing fails after native completion, the caller still gets a failed result.
    before = set(private.rglob("native-completed"))
    (private / "fixture-fail-seal").touch()
    result_file = work / "failed-seal.json"
    log = work / "failed-seal.log"
    result = run_installer(
        work, work / "fixture.exe", f"/DIR={program}", "/AIRKAPPROVE=upgrade",
        f"/AIRKRESULT={result_file}", f"/LOG={log}",
    )
    completed, = set(private.rglob("native-completed")) - before
    failure = completed.with_name("observed-failure.txt").read_text(encoding="utf-8")
    if result.returncode != 11 or json.loads(result_file.read_bytes())["state"] != "failed":
        raise AssertionError("the caller did not receive a wrapper failure after native completion")
    if "fixture seal refused after native completion" not in failure or str(
        completed.with_name("operation-request.json")
    ) not in failure:
        raise AssertionError("failure reporting did not identify the exact retained request")
    return {"name": "upgrade-index-outcomes", "exit": 0, "outcomes": [case[0] for case in cases], "failed_seal": 11}


def visible_leftovers_journey(work, program, original, name):
    uninstaller, = program.glob("unins*.exe")
    request = json.loads(original.read_bytes())
    request["kind"] = "uninstall"
    request["operation_id"] = uuid.uuid4().hex
    purge = name == "uninstall-visible-purge-leftovers"
    silent = name == "uninstall-silent-leftovers"
    plain = name == "uninstall-plain-leftovers"
    request["options"] = {"login_startup": False, "start": False, "delete_indexes": "purge" if purge else "keep"}
    request["acknowledgements"]["index_reset"] = purge
    for role, filename, contents in (
        ("data", "old-index", "predecessor index"), ("state", "old-record", "predecessor record"),
    ):
        saved = fixture_path(work, Path(request["locations"][role]) / filename)
        saved.parent.mkdir(parents=True, exist_ok=True)
        saved.write_text(contents, encoding="utf-8")
    operation = work / "private/visible-operation.json"
    raw = (json.dumps(request, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    operation.write_bytes(raw)
    (work / "private/show-uninstall-leftovers").touch()
    captions = set()
    log = work / "visible-uninstall.log"
    dialogs = {"silent_dialogs": captions} if silent else {"visible": captions}
    result = run_installer(work, uninstaller, f"/AIRKOPERATION={operation}", f"/LOG={log}", **dialogs)
    text = log.read_text(encoding="utf-8")
    if operation.with_name("observed-program-cleanup.json").read_bytes() != raw:
        raise AssertionError("native cleanup did not finish the original removal")
    if (result.returncode or uninstaller.exists() or uninstaller.with_suffix(".dat").exists()
            or (program / "bin/airk.exe").exists()):
        raise AssertionError(f"visible uninstall exited {result.returncode} after native cleanup: {text.splitlines()[-20:]}")
    if "CurUninstallStepChanged raised an exception" in text or "Could not call proc" in text:
        raise AssertionError("the uninstaller raised an exception while showing its report")
    if LEFTOVER_SUMMARY not in text:
        raise AssertionError("the cleanup helper did not write and log the temporary report")
    if silent or plain:
        if "AIRK setup leftovers" in captions or "fixture leftovers memo:" in text:
            raise AssertionError("a silent or plain fallback removal displayed the custom report window")
        if plain and "The AIRK leftover summary could not be displayed." not in text:
            raise AssertionError("the plain message box fallback was not shown")
    elif "AIRK setup leftovers" not in captions or (
        f"fixture leftovers memo: {LEFTOVER_SUMMARY}" not in text
        or "fixture Open full report points to an existing file" not in text
    ):
        raise AssertionError("the visible uninstall did not display the native leftovers notice and report button")
    for role, filename in (("data", "old-index"), ("state", "old-record")):
        if (Path(request["locations"][role]) / filename).exists() == purge:
            raise AssertionError(f"the removal did not apply its {request['options']['delete_indexes']} choice")
    outcomes = [path.read_text(encoding="utf-8") for path in (work / "private").rglob("wrapper-outcome.txt")]
    if "complete\noperation_sha256=" + hashlib.sha256(raw).hexdigest() + "\n" not in outcomes:
        raise AssertionError("the visible uninstall did not close its wrapper receipt")
    return {"visible_dialogs": sorted(captions), "uninstall_exit": result.returncode}


def log_event(label, expressions):
    return "Log('" + label + "'" + "".join(f"\n    + ' ' + IntToStr({item})" for item in expressions) + ");"


def read_setup_log(work):
    try:
        return (work / "setup.log").read_text(encoding="utf-8")
    except (OSError, ValueError):
        return ""  # Setup may still be creating or extending its log.


def fixture_event(log, label, count):
    """Return the numbers of the newest event, or None if it is missing or unfinished."""
    if not log.endswith("\n"):
        return None
    events = [line.partition(label)[2].split() for line in log.split("\n") if label in line]
    if not events or len(events[-1]) != count or not all(value.isdecimal() for value in events[-1]):
        return None
    return tuple(map(int, events[-1]))


def wizard_page(log):
    values = fixture_event(log, PAGE_EVENT, len(WizardPage._fields))
    return None if values is None else WizardPage(*values)


def track_retry_consent(source):
    anchor = "    if Reviewing then Result := Form.ShowModal = mrOk"
    assert source.count(anchor) == 1
    event = log_event(CONSENT_EVENT, ("Form.Handle", "OKButton.Handle", "CancelButton.Handle"))
    return source.replace(anchor, "    if Reviewing then " + event + "\n" + anchor)


def track_retry_wizard(source):
    declaration = "procedure CurPageChanged(CurPageID: Integer);\nbegin\n"
    if source.count(declaration) != 1:
        raise ValueError("retry fixture lost the wizard page event")
    end = "\nend;\n\n{ Unattended installs take the same choices as arguments"
    if source.count(end) != 1:
        raise ValueError("retry fixture lost the end of the wizard page event")
    return source.replace(end, "\n  " + log_event(PAGE_EVENT, WIZARD_PAGE.values()) + end)


def visible_wizard_control(form, control):
    """Read a visible child of the tracked private fixture wizard."""
    from ctypes import wintypes as w
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.IsChild.argtypes, user.IsChild.restype = [w.HWND, w.HWND], w.BOOL
    user.IsWindowVisible.argtypes, user.IsWindowVisible.restype = [w.HWND], w.BOOL
    send = user.SendMessageTimeoutW
    send.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, ctypes.POINTER(ctypes.c_size_t)]
    send.restype = w.LPARAM
    if not user.IsChild(form, control) or not user.IsWindowVisible(control):
        return None
    text = ctypes.create_unicode_buffer(8192)
    read = ctypes.c_size_t()
    if not send(control, 0x000D, len(text), ctypes.addressof(text), 2, 50, ctypes.byref(read)):
        return None
    return text.value


@contextlib.contextmanager
def drive_retry_wizard(work, desktop, attempts, *, observe_page=None):
    """Press real buttons only on the private desktop of the compiled fixture."""
    from ctypes import wintypes as w
    u = ctypes.WinDLL("user32", use_last_error=True)
    callback = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    APIs = {
        "OpenDesktopW": ([w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD], w.HANDLE),
        "CloseDesktop": ([w.HANDLE], w.BOOL),
        "EnumDesktopWindows": ([w.HANDLE, callback, w.LPARAM], w.BOOL),
        "EnumChildWindows": ([w.HWND, callback, w.LPARAM], w.BOOL),
        "GetClassNameW": ([w.HWND, w.LPWSTR, ctypes.c_int], ctypes.c_int),
        "GetWindowTextW": ([w.HWND, w.LPWSTR, ctypes.c_int], ctypes.c_int),
        "IsChild": ([w.HWND, w.HWND], w.BOOL),
        "IsWindowVisible": ([w.HWND], w.BOOL),
        "IsWindowEnabled": ([w.HWND], w.BOOL),
        "PostMessageW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL),
        "SendMessageTimeoutW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT,
                                  ctypes.POINTER(ctypes.c_size_t)], w.LPARAM),
    }
    for name, (args, result) in APIs.items():
        function = getattr(u, name)
        function.argtypes, function.restype = args, result
    handle = u.OpenDesktopW(desktop, 0, False, 0x0041)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    last = None
    change = False
    change_completed = False
    tampered = None
    tamper_verified = False
    projection_verified = False
    handled_refusals = 0
    approved_dialogs = set()
    config = work / "private/fixture-retry-case"
    fixture = config.read_text() if config.exists() else ""

    def drive():
        nonlocal last, change, change_completed, tampered, tamper_verified, projection_verified, handled_refusals
        log = read_setup_log(work)
        event = wizard_page(log)
        if event is None:
            return
        page, data_page, form, next_button, back, accept, data_edit, license_page, preparing = event[:9]
        windows = set()

        @callback
        def collect(window, _):
            windows.add(window)
            return True

        u.EnumDesktopWindows(handle, collect, 0)
        if form not in windows:
            return
        if fixture == "setup-retry-expired":
            dialog, install, cancel = fixture_event(log, CONSENT_EVENT, 3) or (None, None, None)
            if dialog in windows and dialog not in approved_dialogs:
                button = install if approved_dialogs else cancel
                if u.IsChild(dialog, button) and u.IsWindowVisible(button) and u.PostMessageW(button, 0x00F5, 0, 0):
                    approved_dialogs.add(dialog)
                    with (work / "retry-decisions.txt").open("a", encoding="utf-8") as receipt:
                        receipt.write(("cancel" if button == cancel else "install") + "\n")
        if not u.IsWindowEnabled(form):
            for window in windows:
                if u.IsWindowVisible(window):
                    title = ctypes.create_unicode_buffer(256)
                    u.GetWindowTextW(window, title, len(title))
                    if title.value == "AIRK setup leftovers":
                        u.PostMessageW(window, 0x0010, 0, 0)  # WM_CLOSE
            return
        if observe_page is not None and observe_page(event) is False:
            return
        count = len(attempts.read_text(encoding="utf-8").splitlines())
        log = read_setup_log(work)
        if wizard_page(log) != event:
            return  # Setup moved on. Decide from its newest page next time.
        refusals = log.count("PrepareToInstall failed:")
        # The preparing page opens before native Setup returns. Do not press
        # Back on its progress view or record an earlier refusal twice.
        if page == preparing and refusals <= handled_refusals:
            return
        projection = work / "private/fixture-lock-projection-once.txt"
        projection_refused = "PrepareToInstall failed: setup_lock_busy: fixture projection refused" in log
        request_refused = "PrepareToInstall failed: AIRK could not retain its setup recovery request." in log
        checkpoint = ""
        if fixture.endswith("-rival") and "Go back to the data locations page and click Next to review Setup before installing." in log:
            raise RivalRequestRefused
        if fixture == "setup-retry" and page == preparing and not projection_verified and projection_refused:
            refused_projection = fixture_path(work, Path(projection.read_text()))
            if refused_projection.exists():
                raise AssertionError("the failed lease left its private projection")
            projection_verified = True
            checkpoint = "projection"
        if fixture == "setup-retry" and page == preparing and count == 1 and not tamper_verified:
            if tampered is None:
                originals = list((work / "private").rglob("operation-request.json"))
                original, = [item for item in originals if item.parent.name.startswith("airk-setup-")]
                tampered = original, original.read_bytes()
                original.write_bytes(tampered[1] + b"\n")
                checkpoint = "tamper"
            elif request_refused:
                original, before = tampered
                if original.read_bytes() != before + b"\n":
                    raise AssertionError("Setup overwrote a changed recovery request")
                original.write_bytes(before)
                tamper_verified = True
                checkpoint = "restore"
        if request_refused and not tamper_verified and tampered is None:
            raise AssertionError("Back and Install unexpectedly refused the saved request")
        location = work / "changed data"
        enabled = lambda button: u.IsChild(form, button) and u.IsWindowVisible(button) and u.IsWindowEnabled(button)
        action, button = "next", next_button
        if page == preparing:
            if count == 3 and not change_completed:
                change = True
            action, button = "back", back
        elif change and page == data_page:
            text = ctypes.create_unicode_buffer(str(location))
            result = ctypes.c_size_t()
            if not u.IsChild(form, data_edit) or not u.SendMessageTimeoutW(
                    data_edit, 0x000C, 0, ctypes.addressof(text), 2, 2000, ctypes.byref(result)):
                raise RuntimeError("could not enter a new data parent")
            change = False
            change_completed = True
        elif change:
            action, button = "back", back
        elif page == license_page and not enabled(next_button):
            action, button = "accept", accept
        if not enabled(button):
            return
        stamp = (page, count, action, checkpoint)
        if stamp == last:
            return
        if u.PostMessageW(button, 0x00F5, 0, 0):
            last = stamp
            if page == preparing:
                handled_refusals = refusals
            with (work / "wizard-steps.txt").open("a", encoding="utf-8") as steps:
                steps.write(f"{page=} {count=} {action=} {checkpoint=}\n")

    def snapshot():
        lines = [f"Setup page event {wizard_page(read_setup_log(work))}"]

        @callback
        def capture(window, _):
            if not u.IsWindowVisible(window):
                return True
            if len(lines) >= 30:
                return False
            classname = ctypes.create_unicode_buffer(100)
            text = ctypes.create_unicode_buffer(4096)
            size = ctypes.c_size_t()
            u.GetClassNameW(window, classname, len(classname))
            if u.SendMessageTimeoutW(window, 0x000D, len(text), ctypes.addressof(text), 2, 50, ctypes.byref(size)):
                if text.value:
                    lines.append(f"{classname.value} {text.value}")
            return True

        @callback
        def scan(window, _):
            if len(lines) >= 30:
                return False
            if u.IsWindowVisible(window):
                capture(window, 0)
                u.EnumChildWindows(window, capture, 0)
            return True

        u.EnumDesktopWindows(handle, scan, 0)
        (work / "wizard-timeout.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")

    try:
        yield drive, snapshot
    finally:
        if not u.CloseDesktop(handle):
            raise ctypes.WinError(ctypes.get_last_error())


class RivalRequestRefused(Exception):
    pass


def setup_retry_journey(work, command, name):
    attempts = work / "private/fixture-interactive-retries.jsonl"
    attempts.touch()
    (work / "private/fixture-retry-case").write_text(name)
    if name == "setup-retry":
        (work / "private/fixture-lock-projection-once.txt").write_text("request refusal")
    try:
        result = run_installer(work, work / "fixture.exe", *command, retry_wizard=attempts)
    except RivalRequestRefused:
        seen = [json.loads(line) for line in attempts.read_text(encoding="utf-8").splitlines()]
        rival = json.loads((work / "private/rival/operation-request.json").read_bytes())
        assert len(seen) == 1 and seen[0]["locations"]["data"] != rival["locations"]["data"]
        log = (work / "setup.log").read_text(encoding="utf-8")
        assert "Another AIRK setup is unfinished." in log
        assert not list((work / "private").rglob("observed-prepare.json"))
        return {"name": name, "different_data_folders": True, "prepare_attempts": 0}
    seen = [json.loads(line) for line in attempts.read_text(encoding="utf-8").splitlines()]
    if name != "setup-retry":
        if result.returncode or len(seen) != 2:
            raise AssertionError(f"{name} reached {len(seen)} confirmations, exit {result.returncode}")
        log = (work / "setup.log").read_text(encoding="utf-8")
        if name == "setup-retry-expired":
            decisions = (work / "retry-decisions.txt").read_text().splitlines()
            if seen[0]["operation_id"] == seen[1]["operation_id"] or decisions != ["cancel", "install"] or "The new setup plan was not approved." not in log:
                raise AssertionError("expired Setup did not show a new review and get fresh approval")
        else:
            if seen[0] != seen[1] or "AIRK had already begun this setup. It continues with the folders you chose the first time." not in log or "fixture lookup was temporarily refused" not in log:
                raise AssertionError("Setup did not continue the original admitted operation")
            requests = list((work / "private").rglob("observed-prepare.json"))
            preparations = [json.loads(path.read_bytes()) for path in requests]
            if not preparations or any(request != seen[0] for request in preparations):
                raise AssertionError("continued preparation did not use the exact original request")
            assert (Path(seen[0]["locations"]["program"]) / "bin/rk.cmd").is_file(), "the continued installation lost its shortcut"
            events = [path.read_text() for path in (work / "private").rglob("phase-events.txt")]
            if not any("--prepare" in line and "--review-transition" not in line
                       for event in events for line in event.splitlines()):
                raise AssertionError("the continuation submitted reviewed placement arguments again")
        return {"name": name, "confirmations": len(seen)}
    if result.returncode or len(seen) != 4:
        raise AssertionError(f"same-window retries reached {len(seen)} native confirmations; exit {result.returncode}")
    expected = (work / "changed data")
    if Path(seen[-1]["locations"]["data"]).parents[3] != expected:
        raise AssertionError("the next setup used a data folder from before Back")
    if seen[0] != seen[1] or seen[1] != seen[2] or seen[-1]["operation_id"] == seen[0]["operation_id"]:
        raise AssertionError("an unchanged retry changed its request or a changed review recycled it")
    steps = (work / "wizard-steps.txt").read_text()
    if any(f"checkpoint='{case}'" not in steps for case in ("projection", "tamper", "restore")):
        raise AssertionError("did not prove failed projection cleanup and changed request refusal")
    choices = (work / "private/fixture-prepare-choices.txt").read_text().splitlines()
    if choices != ["rk", "rk", "rk"]:
        raise AssertionError(f"each Prepare must receive a shortcut, got {choices}")
    deadlines = [int(item) for item in (work / "private/fixture-confirm-deadlines.txt").read_text().splitlines()]
    if len(deadlines) != 4 or any(first >= second for first, second in zip(deadlines, deadlines[1:])):
        raise AssertionError(f"Back and Install did not acquire a new wrapper lease: {deadlines}")
    log = (work / "setup.log").read_text(encoding="utf-8")
    if any(log.count(reason) != 1 for reason in (
            "PrepareToInstall failed: setup_action_changed: fixture review was refused",
            "PrepareToInstall failed: index_storage_busy: fixture index is in use",
            "PrepareToInstall failed: setup_lock_busy: fixture lock was busy")):
        raise AssertionError("the wizard did not show each of the three native refusals")
    return {"name": "setup-retry", "confirmations": len(seen), "changed_data": str(expected)}


def settings_approval_journey(work, program):
    action = work / "private/fixture-action.txt"
    action.write_text("new-settings")
    common = ["/DIR=" + str(program), "/SKIPPATHALIASCHECK"]
    for choice in ((), ("/AIRKAPPROVE=repair",), ("/ACKNOWLEDGE-RESET=1",)):
        run = run_installer(work, work / "fixture.exe", *common, *choice,
                            "/LOG=" + str(work / ("refused-settings-" + str(len(list(work.glob("refused-settings-*")))) + ".log")))
        if run.returncode == 0 or list((work / "private").rglob("observed-prepare.json")):
            raise AssertionError("unattended Setup changed damaged settings without their typed approval")
    action.write_text("reuse")
    stale = run_installer(work, work / "fixture.exe", *common, "/AIRKAPPROVE=new-settings")
    if stale.returncode == 0 or list((work / "private").rglob("observed-prepare.json")):
        raise AssertionError("old new-settings approval matched a healthy installation")
    action.write_text("new-settings")
    accepted = run_installer(work, work / "fixture.exe", *common, "/AIRKAPPROVE=new-settings",
                             "/LOG=" + str(work / "settings-approved.log"))
    if accepted.returncode != 0:
        raise AssertionError(f"typed settings approval exited {accepted.returncode}")
    events = "\n".join(path.read_text() for path in (work / "private").rglob("phase-events.txt"))
    for phase in ("--confirm-review", "--prepare"):
        seen = [line for line in events.splitlines() if phase in line]
        if len(seen) != 1 or "--confirm-damaged-state-reset" not in seen[0]:
            raise AssertionError(f"wrong settings consent at {phase}: {seen}")
    return {"name": "settings-approval", "refused": 4, "continued": 1}


def scenario(root, name, native_exit, path_failure, iscc, source_path=None, *, compile_only=False):
    source_path=source_path or SOURCE
    source_bytes=source_path.read_bytes()
    work = root / name
    if name == "long-profile":
        # As long as the private profile in which VS Code first met this.
        work /= "p" * max(1, 130 - len(str(work / "p" / "private")) + 1)
    work.mkdir(parents=True)
    payload = work / "payload"
    for item in ("service", "bin", "notices"):
        (payload / item).mkdir(parents=True, exist_ok=True)
    code = work / "stub.cs"
    code.write_text(STUB.replace("FIXTURE_ROOT", json.dumps(str(work / "private"))).replace("MARK_PLACED", "true" if name=="resume-native-completion" else "false").replace("MUTEX_NAME", "AIRK.InertWrapper."+uuid.uuid4().hex).replace("FINAL_EXIT", str(native_exit)).replace("SAY_STARTER_ADVISORY", "true" if name in ("unicode-success", "native-failure") else "false").replace("SEAL_EXIT", "8" if name=="seal-failure" else "0").replace("SCENARIO_ROOT", json.dumps(str(work))), encoding="utf-8")
    result = run([CSC, "/nologo", "/r:System.Web.Extensions.dll", "/target:exe", "/out:" + str(payload / "service/airksvc.exe"), code])
    if result.returncode: raise RuntimeError(result.stdout.decode(errors="replace"))
    (payload / "bin/airk.exe").write_bytes((payload / "service/airksvc.exe").read_bytes())
    (payload / "notices/LICENSE").write_text("Inert test fixture", encoding="utf-8")
    (payload / "payload-inventory.json").write_text("{}", encoding="utf-8")
    source = source_bytes.decode("utf-8").replace("\r\n", "\n")
    source = isolate_source(source, work, name)
    if name.startswith("setup-retry"):
        source = track_retry_wizard(source)
    if name == "setup-retry-expired":
        source = track_retry_consent(source)
    if name == "setup-retry-admitted":
        # The production dialog's exact notice is checked in the setup log.
        source = source.replace("    MsgBox(ContinueSetupText, mbInformation, MB_OK);", "")
    (work / "private").mkdir()
    allow_finalization = work / "private/allow-wrapper-finalization"
    if name == "resume-finalization":
        (work / "private/fixture-cleanup-continuations.jsonl").touch()
    source = replace_procedure(
        source, "AddOwnedUserPath",
        f"  if not FileExists('{allow_finalization}') then RaiseException('inert PATH refusal');"
        if path_failure else "  Log('fixture: PATH untouched');",
    )
    source = replace_procedure(source, "RemoveOwnedUserPath", "  if not FileExists(ExtractFileDir(ExpandConstant('{param:AIRKOPERATION|}')) + '\\wrapper-removal-allowed') then RaiseException('inert removal PATH refusal');" if name=="uninstall-resume" else "  Log('fixture: PATH untouched');")
    if name in ("uninstall-handoff","uninstall-resume"):
        destination=str(work).replace("'","''")
        probe=("  if (CurStep = ssPostInstall) or (CurStep = ssDone) then begin\n"
               "    PairExe := ExpandConstant('{uninstallexe}');\n"
               "    PairData := ChangeFileExt(PairExe, '.dat');\n"
               "    if CurStep = ssPostInstall then PairEvent := 'post' else PairEvent := 'done';\n"
               "    if not SaveStringToFile('"+destination+"\\pair-' + PairEvent + '.txt',\n"
               "      GetSHA256OfFile(PairExe) + #10 + GetSHA256OfFile(PairData) + #10, False) then\n"
               "      RaiseException('Cannot capture pair finalization proof.');\n"
               "  end;\n")
        source = add_install_step_probe(source, probe, variables="  PairExe, PairData, PairEvent: String;\n")
    if name == "upgrade-index-outcomes" or name in LEFTOVER_REMOVALS:
        modal = "    Form.ActiveControl := Memo;\n    if Reviewing then Result := Form.ShowModal = mrOk"
        if source.count(modal) != 1:
            raise ValueError("fixture lost the leftovers form")
        source = source.replace(modal, modal.replace(
            "    if Reviewing then Result := Form.ShowModal = mrOk",
            "    Log('fixture leftovers memo: ' + Memo.Text);\n"
            "    if (ReportPath <> '') and FileExists(ReportPath) then\n"
            "      Log('fixture Open full report points to an existing file');\n"
            "    if Reviewing then Result := Form.ShowModal = mrOk",
        ))
    if name == "upgrade-index-outcomes":
        show = "      if not WizardSilent then begin\n        try\n          ShowCompletedSetupLeftovers("
        if source.count(show) != 1:
            raise ValueError("fixture lost the closing setup report dispatch")
        # Keep installer approval silent and exercise the actual report window on the private desktop.
        source = source.replace(show, show.replace("if not WizardSilent then begin", "begin"))
    if name == "uninstall-plain-leftovers":
        sizing = "  if not GetMonitorInfoW(MonitorFromWindow(NoticeParent, MONITOR_DEFAULTTONEAREST), Info) then Exit;"
        if source.count(sizing) != 1:
            raise ValueError("fixture lost the report window sizing check")
        source = source.replace(sizing, "  Exit;")
    if name in ("kept-data", "upgrade-index-outcomes"):
        source = add_install_step_probe(
            source,
            "  if CurStep = ssDone then Log(FinishText(StartConfirmed, KeepsIndexes,\n"
            "    IndexesAgain, IndexRefused, GuidesFirstFolder, False, ''));\n",
        )
    script = work / "fixture.iss"
    script.write_text(source, encoding="utf-8-sig")
    digest = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
    command = [iscc, "/Qp", "/DAirkVersion=1.8.35", "/DAirkLegacyLayout=1", "/DAirkPayload="+str(payload),
               "/DAirkOutput="+str(work), "/DAirkArtifact=fixture",
               "/DAirkInventorySHA="+digest(payload / "payload-inventory.json"),
               "/DAirkBinarySHA="+digest(payload / "service/airksvc.exe"),
               "/DAirkCtlBinarySHA="+digest(payload / "bin/airk.exe"),
               "/DAirkGuide="+str(work / "guide.txt"), script]
    (work / "guide.txt").write_text("Inert guide fixture\n", encoding="utf-8")
    result = run(command)
    (work / "compile.log").write_bytes(result.stdout + result.stderr)
    if result.returncode: raise RuntimeError((work / "compile.log").read_text(errors="replace"))
    if compile_only:
        return {
            "name": name, "exit": result.returncode, "fixture_sha256": digest(script),
            "installer_sha256": digest(work / "fixture.exe"),
        }
    program = work / "program \u00e9 \u65e5\u672c\u8a9e \U0001f431"
    flags = ["/SKIPPATHALIASCHECK"] if name == "skip-path-alias-check" else []
    command = [*flags, "/DIR="+str(program),
               "/DATA="+str(work / "data \u00e9"), "/CACHE="+str(work / "cache \u65e5\u672c\u8a9e"), "/LOG="+str(work / "setup.log")]
    if name == "uninstall-discover":
        command = [argument for argument in command if not argument.startswith(("/DATA=", "/CACHE="))]
    replacement_canaries = {}
    if name == "trim-scalar-placement-recovery":
        private = work / "private"
        install_id = "4a" * 16
        prior_digest = "7b" * 32
        verified_program = fixture_path(work, program)
        marker = {"program": str(verified_program), "install_id": install_id, "record_sha256": prior_digest}
        (private / "fixture-verified-1915.json").write_text(json.dumps(marker), encoding="utf-8")
        (private / "fixture-uninstall-app-path").write_text(str(verified_program), encoding="utf-8")
        (private / "fixture-uninstall-registration").touch()
        for role in ("data", "state", "cache", "logs"):
            path = work / "old 1.9 storage" / role / "preserve.bin"
            path.parent.mkdir(parents=True)
            old_bytes = f"1.9.15 {role} contents\n".encode()
            path.write_bytes(old_bytes)
            replacement_canaries[path] = old_bytes

    if name == "predecessor-removal-required":
        canaries = {
            program / "service/airksvc.exe": b"predecessor image",
            work / "data \u00e9/data/indexes/old-index": b"predecessor index",
            work / "source.txt": b"original source",
        }
        for file, contents in canaries.items():
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(contents)
        result = run_installer(work, work / "fixture.exe", "/ACKNOWLEDGE-RESET", *command)
        if result.returncode == 0 or list((work / "private").rglob("*")):
            raise AssertionError("fresh setup did not stop on the native removal blocker, or its review left files")
        if "clean_break_uninstall_required" not in (work / "setup.log").read_text(encoding="utf-8"):
            raise AssertionError("the native clean-break reason was lost")
        if any(p.name in ("observed-prepare.json", "observed-complete.json", "observed-seal.json")
               for p in (work / "private").rglob("observed-*.json")):
            raise AssertionError("live predecessor admitted placement or finalization")
        if any(file.read_bytes() != contents for file, contents in canaries.items()):
            raise AssertionError("refused replacement modified the predecessor or source")
        return {"name": name, "exit": result.returncode, "predecessor_preserved": True}
    if name.startswith("setup-retry"):
        return setup_retry_journey(work, command, name)
    if name == "kept-data":
        return kept_data_journey(work, program)
    if name == "upgrade-index-outcomes":
        return upgrade_index_outcomes(work, program)
    if name in ("setup-choices", "long-profile"):
        journey = setup_choices_journey if name == "setup-choices" else long_profile_journey
        return journey(work, program, [item for item in command if not item.startswith("/LOG=")])
    if name == "settings-approval":
        return settings_approval_journey(work, program)
    result = run_installer(work, work / "fixture.exe", *command)
    expected = 11 if native_exit or path_failure or name=="seal-failure" else 0
    if result.returncode != expected:
        raise AssertionError(f"{name}: exit {result.returncode}, expected {expected}; {work / 'setup.log'}")
    if name in ("unicode-success", "native-failure"):
        diagnostic = "A Windows job may stop AIRK when the program that started it closes, even with Keep running on."
        log = (work / "setup.log").read_text(encoding="utf-8")
        if (diagnostic in log) != (name == "unicode-success"):
            raise AssertionError(f"{name}: unexpected setup progress advisory")
    requests = list((work / "private").rglob("operation-request.json"))
    if not requests: raise AssertionError("recovery requests missing")
    initial_request_bytes={p:p.read_bytes() for p in requests}
    for request in requests:
        raw = request.read_bytes()
        value = json.loads(raw)
        canonical = (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
        if raw != canonical: raise AssertionError("noncanonical UTF-8 operation")
    pairs=0
    for prepared in (work / "private").rglob("observed-prepare.json"):
        completed=prepared.with_name("observed-complete.json")
        if completed.exists():
            if prepared.read_bytes()!=completed.read_bytes(): raise AssertionError("operation changed between prepare and completion")
            probe=json.loads(prepared.with_name("observed-plan.json").read_bytes())
            reviewed=json.loads(prepared.read_bytes())
            if probe["operation_id"]!=reviewed["operation_id"] or probe["created_unix_ms"]!=reviewed["created_unix_ms"]:
                raise AssertionError("the wrapper regenerated identity after review")
            for role in ("program", "data", "state", "cache", "logs"):
                projected=prepared.with_name("plan-location-"+role+".txt").read_bytes()
                if projected != (reviewed["locations"][role] + "\n").encode():
                    raise AssertionError("prepare did not receive the native location for "+role)
            pairs+=1
    if pairs!=1: raise AssertionError("missing original operation phase continuity")
    phase_events = "\n".join(p.read_text() for p in (work / "private").rglob("phase-events.txt"))
    if "--probe-cli-alias" in phase_events:
        raise AssertionError("silent setup ran the interactive alias preview")
    if name == "skip-path-alias-check":
        prepared = next((work / "private").rglob("observed-prepare.json"))
        request = json.loads(prepared.read_bytes())
        if request["requested_by"] != "inno" or request["options"] != {
            "login_startup": False, "start": True, "delete_indexes": "keep",
            "skip_path_alias_check": True,
        }:
            raise AssertionError("silent setup did not bind the alias opt-out to the original request")
        if any(argument in phase_events for argument in (
            "--auto-cli-alias", "--no-cli-alias", "--cli-alias ",
            "--cli-alias-search-path",
        )):
            raise AssertionError("silent opt-out still passed an alias action to native setup")
        if any(phase not in phase_events for phase in ("--plan", "--prepare", "--seal-inno")):
            raise AssertionError("silent opt-out skipped an upgrade phase")
    cleanup = None
    if name in ("resume-placement", "resume-finalization", "resume-native-completion", "trim-scalar-placement-recovery"):
        operations=list((work / "private").rglob("observed-complete.json"))
        if len(operations)!=1: raise AssertionError("ambiguous original operation")
        original=operations[0].with_name("operation-request.json")
        retained=original.read_bytes()
        before = {path: path.read_text() for path in (work / "private").rglob("phase-events.txt")}
        if replacement_canaries:
            accepted = json.loads(retained)
            expected_bases = {
                "data": work / "data \u00e9", "state": work / "data \u00e9",
                "cache": work / "cache \u65e5\u672c\u8a9e", "logs": work / "cache \u65e5\u672c\u8a9e",
            }
            expected = {"program": str(verified_program)}
            for role, base in expected_bases.items():
                expected[role] = str(base / "trim" / install_id / role / ("indexes" if role == "data" else "service"))
            if accepted["kind"] != "upgrade" or accepted["locations"] != expected:
                raise AssertionError("verified 1.9.15 replacement did not keep the program and use the fresh roots")
            if f'--review-prior-record-sha256 "{prior_digest}"' not in phase_events:
                # The inert argv recorder joins already-decoded arguments.
                if f"--review-prior-record-sha256 {prior_digest}" not in phase_events:
                    raise AssertionError("Prepare did not receive the native prior-record digest")
            saved_defaults = work / "private/fixture-previous-data.txt"
            previous_data = saved_defaults.read_bytes() if saved_defaults.exists() else b""
            for path in original.parent.glob("plan-*.txt"):
                path.write_text("corrupt prior projection", encoding="utf-8")
        original.with_name("resume-allowed").write_text("resume original")
        if name == "resume-finalization":
            allow_finalization.write_text("finish the original wrapper", encoding="utf-8")
            resume_flags = [argument for argument in command if not argument.startswith("/LOG=")]
        else:
            resume_flags = ["/AIRKOPERATION=" + str(original)]
        resumed = run_installer(work, work / "fixture.exe", *resume_flags, "/LOG=" + str(work / "resume.log"))
        if resumed.returncode!=0: raise AssertionError("original operation resume failed: "+str(resumed.returncode))
        if original.read_bytes()!=retained: raise AssertionError("resume changed original request")
        if {json.loads(p.read_bytes())["operation_id"] for p in (work / "private").rglob("operation-request.json")}!={json.loads(p.read_bytes())["operation_id"] for p in requests}: raise AssertionError("resume created a new operation key")
        if any(p.read_bytes()!=raw for p,raw in initial_request_bytes.items()): raise AssertionError("resume changed an existing original or plan request")
        if any(p.read_bytes()!=retained for p in (work / "private").rglob("operation-request.json") if p not in initial_request_bytes): raise AssertionError("new producer projection changed original operation bytes")
        added = "".join(
            path.read_text()[len(before.get(path, "")):]
            for path in (work / "private").rglob("phase-events.txt")
        )
        if name == "resume-finalization":
            projected, = [
                path.read_text(encoding="utf-8")
                for path in (work / "private").rglob("recovery-matching-inno-request.txt")
                if path.stat().st_size
            ]
            if fixture_path(work, Path(projected)).read_bytes() != retained:
                raise AssertionError("automatic finalization did not recover the admitted request")
        if name == "resume-finalization":
            cleanup, = [json.loads(line) for line in (work / "private/fixture-cleanup-continuations.jsonl")
                        .read_text(encoding="utf-8").splitlines()]
            if (Path(cleanup["original"]) != original or cleanup["original_hash"] != cleanup["cleanup_hash"]
                    or not cleanup["original_outcome"].startswith("failed\n")
                    or cleanup["wrapper_outcome"] != f"complete\noperation_sha256={cleanup['original_hash']}\n"):
                raise AssertionError("compiled continuation did not pass exact current proof and original failure")
        if name=="resume-finalization" and ("--prepare" in added or " --seal-inno" not in added or added.count("__airk_role")!=1):
            raise AssertionError("completed native operation was replayed instead of wrapper finalization")
        if name=="resume-native-completion" and ("--prepare" in added or "--seal-inno" not in added or added.count("__airk_role")!=2):
            raise AssertionError("placed candidate was overwritten or native completion was skipped")
        if name in ("resume-placement", "trim-scalar-placement-recovery") and ("--prepare" not in added or "--seal-inno" not in added):
            raise AssertionError("admitted original placement did not resume prepare/completion")
        if replacement_canaries:
            resumed_defaults = saved_defaults.read_bytes() if saved_defaults.exists() else b""
            if "--review-" in added or resumed_defaults != previous_data:
                raise AssertionError("resumed replacement reused review arguments or changed saved UI defaults")
            if any(path.read_bytes() != contents for path, contents in replacement_canaries.items()):
                raise AssertionError("resumed replacement modified 1.9.15 storage")
        native_exit=0
        path_failure=False
    seals=list((work / "private").rglob("observed-seal.json"))
    if native_exit or path_failure:
        if seals: raise AssertionError("seal ran before successful native and PATH completion")
    elif len(seals)!=1 or seals[0].read_bytes()!=seals[0].with_name("operation-request.json").read_bytes():
        raise AssertionError("seal did not receive the retained original operation bytes")
    if name in ("uninstall-handoff","uninstall-resume"):
        pairs=list(program.glob("unins*.exe"))
        if len(pairs)!=1:raise AssertionError("ambiguous finalized fixture pair")
        exe_digest = digest(pairs[0])
        exe_bytes = pairs[0].stat().st_size
        final=(exe_digest+"\n"+digest(pairs[0].with_suffix(".dat"))+"\n").encode("ascii")
        if (work / "pair-post.txt").read_bytes()!=final or (work / "pair-done.txt").read_bytes()!=final:
            raise AssertionError("uninstall EXE/DAT changed after wrapper finalization event")
        original=next((work / "private").rglob("observed-complete.json"))
        request=json.loads(original.read_bytes())
        request["kind"]="uninstall"
        request["operation_id"]=uuid.uuid4().hex
        request["options"]={"login_startup":False,"start":False,"delete_indexes":"keep"}
        operation=work / "private/handoff-operation.json"
        raw=(json.dumps(request,ensure_ascii=False,separators=(",",":"))+"\n").encode("utf-8")
        operation.write_bytes(raw)
        uninstallers=list(program.glob("unins*.exe"))
        if len(uninstallers)!=1: raise AssertionError("ambiguous fixture uninstaller")
        reject_cleanup = operation.with_name("reject-program-cleanup")
        restart_guidance = "Start the AIRK uninstaller again to continue the saved removal."
        if name=="uninstall-handoff":
            refusal = operation.with_name("refuse-unstarted-removal")
            refusal.write_text("inert purge refusal", encoding="utf-8")
            log = work / "uninstall-unstarted.log"
            before_outcomes = set((work / "private").rglob("wrapper-outcome.txt"))
            rejected = run_installer(work, uninstallers[0], "/AIRKOPERATION=" + str(operation),
                                     "/LOG=" + str(log))
            outcome, = set((work / "private").rglob("wrapper-outcome.txt")) - before_outcomes
            failure = outcome.read_text(encoding="utf-8")
            if (rejected.returncode == 0 or not uninstallers[0].is_file()
                    or not (program / "service/airksvc.exe").is_file()
                    or not failure.startswith("failed\npurge_refused: retire the separately stored project index")
                    or restart_guidance in failure
                    or "/AIRKOPERATION=" in failure
                    or "Fixture leaves agent configuration untouched" in log.read_text(encoding="utf-8")
                    or operation.with_name("observed-program-cleanup.json").exists()):
                raise AssertionError("an unstarted refusal advertised resume or changed the installation")
            refusal.unlink()
            reject_cleanup.write_text("inert cleanup refusal")
        if name == "uninstall-resume":
            reject_cleanup.write_text("inert cleanup refusal", encoding="utf-8")
        removed=run_installer(work, uninstallers[0], "/AIRKOPERATION="+str(operation), "/LOG="+str(work / "uninstall.log"))
        if name=="uninstall-handoff":
            if removed.returncode==0 or not uninstallers[0].exists() or not (program / "service/airksvc.exe").exists():
                raise AssertionError("native program cleanup refusal did not fail before tracked removal")
            outcomes = [path.read_text(encoding="utf-8") for path in (work / "private").rglob("wrapper-outcome.txt")]
            failure, = [text for text in outcomes if text.startswith("failed\n") and "inert program cleanup refused" in text]
            if any(text.startswith("complete\n") and hashlib.sha256(raw).hexdigest() in text for text in outcomes):
                raise AssertionError("native program cleanup refusal reported completion")
            literal = r"((?:[^'‘’‚‛]|''|‘‘|’’|‚‚|‛‛)*)"
            resume_match = re.search(
                rf"^& '{literal}' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "
                rf"'/AIRKOPERATION={literal}' '/AIRKRECOVERYIMAGE={literal}'$",
                failure, re.MULTILINE,
            )
            if resume_match is None or restart_guidance not in failure:
                raise AssertionError("native program cleanup refusal lost its PowerShell command or restart guidance")
            wrapper, saved_request, retained_image = (
                fixture_path(work, Path(re.sub(r"(['‘’‚‛])\1", r"\1", value)))
                for value in resume_match.groups()
            )
            if wrapper != uninstallers[0] or saved_request.read_bytes() != raw:
                raise AssertionError("printed recovery command changed uninstall authority")
            rejected_lock = work / "private/reject-wrapper-lock"
            rejected_lock.write_text("inert prior removal owner", encoding="utf-8")
            before_outcomes = set((work / "private").rglob("wrapper-outcome.txt"))
            again = run_installer(work, wrapper, "/LOG=" + str(work / "uninstall-again.log"))
            second, = set((work / "private").rglob("wrapper-outcome.txt")) - before_outcomes
            second_failure = second.read_text(encoding="utf-8")
            if (again.returncode == 0 or not wrapper.is_file()
                    or "installation_in_progress: An AIRK uninstall is not finished" not in second_failure
                    or "wrapper-outcome.txt in the earlier airk-setup-recovery-*" not in second_failure):
                raise AssertionError("the second uninstall did not disclose the earlier removal")
            # It found the saved removal before the refusal, so it may offer that one and nothing else.
            offered = re.search(rf"'/AIRKOPERATION={literal}' '/AIRKRECOVERYIMAGE={literal}'$", second_failure, re.MULTILINE)
            if offered is None or restart_guidance not in second_failure:
                raise AssertionError("the second uninstall found the saved removal and gave no way to continue it")
            offered_request, offered_image = (
                fixture_path(work, Path(re.sub(r"(['‘’‚‛])\1", r"\1", value))) for value in offered.groups())
            if offered_request.read_bytes() != raw or digest(offered_image) != digest(retained_image):
                raise AssertionError("the second uninstall offered another request or image than the saved removal")
            rejected_lock.unlink()
            reject_cleanup.unlink()
            removed = run_installer(work, wrapper, "/AIRKOPERATION=" + str(saved_request),
                                    "/AIRKRECOVERYIMAGE=" + str(retained_image), "/LOG=" + str(work / "uninstall-retry.log"))
        if name=="uninstall-resume":
            if removed.returncode==0 or not (program / "service/airksvc.exe").exists(): raise AssertionError("failed outer removal was not preserved")
            log = (work / "uninstall.log").read_text(encoding="utf-8")
            if "AIRK kept the user PATH after uninstall" not in log or "inert program cleanup refused" not in log:
                raise AssertionError("late PATH failure did not warn and proceed to native cleanup")
            reject_cleanup.unlink()
            retained_images=list((work / "private").rglob("airk-setup.exe"))
            retained_image=next(path for path in retained_images if path.parent.name not in {original.parent.parent.name})
            operation.with_name("wrapper-removal-allowed").write_text("finish original outer removal")
            before=operation.with_name("phase-events.txt").read_bytes()
            (program / "service/airksvc.exe").unlink()
            removed=run_installer(work, uninstallers[0], "/AIRKOPERATION="+str(operation), "/AIRKRECOVERYIMAGE="+str(retained_image), "/LOG="+str(work / "uninstall-resume.log"))
            if operation.with_name("phase-events.txt").read_bytes()!=before: raise AssertionError("successful original native removal was replayed")
        if removed.returncode!=0 or (program / "service/airksvc.exe").exists(): raise AssertionError("fixture uninstall did not remove its payload")
        if operation.with_name("observed-complete.json").read_bytes()!=raw: raise AssertionError("uninstaller recreated the handed-off operation")
        if operation.with_name("observed-program-cleanup.json").read_bytes()!=raw:
            raise AssertionError("native program cleanup did not precede tracked-file removal with the original operation")
        if operation.with_name("observed-exclusive-dat.txt").read_text() != "sharing violation":
            raise AssertionError("the compiled wrapper did not hold the DAT through native finish")
        launcher = json.loads(operation.with_name("observed-inno-launcher.json").read_bytes())
        launcher_image = fixture_path(work, Path(launcher["image"]))
        if launcher_image.name.casefold() != "_unins.tmp" or (
            launcher["bytes"], launcher["sha256"], launcher["access"]
        ) != (exe_bytes, exe_digest, 0x1450):
            raise AssertionError("the direct launcher was not the byte-identical, inspectable Inno copy")
    journey = {"synthetic_prior_storage_preserved": True, "install_id": install_id} if replacement_canaries else {}
    if cleanup is not None:
        journey["continuation_cleanup_input"] = cleanup
    if replacement_canaries:
        (work / "private/native-recovered").touch()
        journey.update(uninstall_flag_journey(work, program, purge=False))
        probes = list((work / "private").rglob("observed-installed-location-probe.json"))
        if len(probes) != 1:
            raise AssertionError("Settings removal did not request verified location scalars exactly once")
        probe = json.loads(probes[0].read_bytes())
        if probe["kind"] != "uninstall" or probe["locations"] == accepted["locations"]:
            raise AssertionError("the discovery probe already contained the new installed roots")
        if any(path.read_bytes() != contents for path, contents in replacement_canaries.items()):
            raise AssertionError("removing Trim changed retired storage")
    if name == "populated-reinstall":
        original, = (work / "private").rglob("observed-complete.json")
        journey = populated_reinstall(work, program, command, original)
    if name in ("uninstall-keep-flags", "uninstall-purge-flags"):
        journey = uninstall_flag_journey(work, program, name == "uninstall-purge-flags")
    if name == "uninstall-discover":
        original, = (work / "private").rglob("observed-complete.json")
        journey = uninstall_discovery_journey(work, program, original)
    if name in LEFTOVER_REMOVALS:
        original, = (work / "private").rglob("observed-complete.json")
        journey = visible_leftovers_journey(work, program, original, name)
    images = list((work / "private").rglob("airk-setup.exe"))
    if not images or any(digest(image) != digest(payload / "service/airksvc.exe") for image in images):
        raise AssertionError("verified recovery image missing or changed")
    if source_path.read_bytes()!=source_bytes: raise AssertionError("wrapper source changed during fixture execution")
    logs = [work / "setup.log"]
    relay_log = work / "setup.log.headless.log"
    if relay_log.exists():
        raise AssertionError("direct silent setup unexpectedly used the headless relay")
    for log in logs:
        text=log.read_text(encoding="utf-8",errors="strict")
        if "Setup version: Inno Setup version 6.7.1" not in text: raise AssertionError("wrong Inno runtime version")
        for temporary in re.findall(r"Created temporary directory: (.+)",text):
            if Path(temporary.strip()).exists(): raise AssertionError("owned installer temporary directory survived completion")
    return {"name":name,"exit":result.returncode,"requests":len(requests),"source_sha256":hashlib.sha256(source_bytes).hexdigest(),
            "fixture_sha256":digest(script),"command":[str(x) for x in command], **journey}


def emit_utf8_fixture(root, iscc):
    """Compile the actual serializer with fixed clock/id and inert synthetic roots."""
    source=SOURCE.read_text(encoding="utf-8")
    source=source.replace('  FinalizationFailed: Boolean;','  FinalizationFailed: Boolean;\n  EmittingUtf8Fixture: Boolean;')
    source=source.replace('  GetSystemTimeAsFileTime(Time);',"  if EmittingUtf8Fixture then begin Result := 1800000000000; Exit; end;\n  GetSystemTimeAsFileTime(Time);")
    source=source.replace('function NewOperationId: String;\nbegin',"function NewOperationId: String;\nbegin\n  if EmittingUtf8Fixture then begin Result := '"+'0e'*16+"'; Exit; end;")
    prefix='C:'+chr(92)+'Users'+chr(92)+'fixture-'+chr(0xe9)+'-'+''.join(map(chr,[0x65e5,0x672c,0x8a9e]))+'-'+chr(0x1f642)
    destination=str(root/'wrapper_utf8_operation.json').replace("'","''")
    procedure="procedure EmitUtf8OperationFixture;\nvar\n  Operation: String;\nbegin\n  EmittingUtf8Fixture := True;\n  try\n    Operation := WriteOperation('install', LocationsJson('"+prefix+"\\Programs\\AIRK', '"+prefix+"\\AIRK', '"+prefix+"\\AIRKCache'), '"+'5'*64+"', 'keep', False, False, False, False);\n    if not FileCopy(Operation, '"+destination+"', True) then RaiseException('Cannot retain UTF8 fixture');\n  finally\n    EmittingUtf8Fixture := False;\n  end;\nend;\n\n"
    source=source.replace('procedure InitializeWizard;\nbegin',procedure+'procedure InitializeWizard;\nbegin\n  EmitUtf8OperationFixture;')
    path=root/'utf8-source.iss';path.write_text(source,encoding='utf-8')
    result=scenario(root,'unicode-emission',0,False,iscc,path)
    raw=(root/'wrapper_utf8_operation.json').read_bytes()
    value=json.loads(raw)
    if value['locations']['program']!=prefix+'\\Programs\\AIRK':raise AssertionError('synthetic Unicode field changed')
    if raw!=(json.dumps(value,ensure_ascii=False,separators=(',',':'))+'\n').encode('utf-8'):raise AssertionError('noncanonical synthetic operation')
    result['case_sha256']=hashlib.sha256(raw).hexdigest()
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--iscc", type=Path, required=True)
    parser.add_argument("--compile-only", action="store_true", help="Compile fixtures without executing setup")
    scenarios = ("native-failure", "path-failure", "seal-failure", "unicode-success",
                 "uninstall-handoff", "resume-placement", "resume-finalization", "uninstall-resume",
                 "resume-native-completion", "skip-path-alias-check", "predecessor-removal-required",
                 "populated-reinstall", "uninstall-keep-flags", "uninstall-purge-flags", "uninstall-discover",
                 "trim-scalar-placement-recovery", "setup-choices", "long-profile", "kept-data",
                 "upgrade-index-outcomes", "setup-retry", "setup-retry-expired", "setup-retry-admitted", "setup-retry-expired-rival", "setup-retry-admitted-rival", "settings-approval") + LEFTOVER_REMOVALS
    parser.add_argument("--scenario", action="append", choices=scenarios)
    parser.add_argument("--emit-utf8",action="store_true",help="Also emit a stable inert canonical I4 operation from the compiled serializer")
    args=parser.parse_args()
    if args.compile_only and args.emit_utf8:
        parser.error("--emit-utf8 requires executing the inert installer")
    compiler = inno_setup.compiler_identity(args.iscc)
    iscc = args.iscc.absolute()
    output = fixture_path(ROOT, args.output.absolute())
    if output == ROOT:
        parser.error('the fixture output must be a fresh subdirectory')
    output.mkdir(parents=True,exist_ok=False)
    names = args.scenario or list(scenarios)
    if len(names)!=len(set(names)):parser.error("Duplicate scenario")
    selected=len(names)+int(args.emit_utf8)
    results=[];started=time.perf_counter();failure=None
    try:
        for name in names:
            results.append(scenario(
                output, name,
                7 if name in ("native-failure", "resume-placement", "resume-native-completion", "trim-scalar-placement-recovery") else 0,
                name in ("path-failure", "resume-finalization"), iscc, compile_only=args.compile_only,
            ))
        if args.emit_utf8:results.append(emit_utf8_fixture(output,iscc))
    except Exception as error:
        failure=str(error)
        raise
    finally:
        scope = "compile only, setup never executed" if args.compile_only else "compiled inert wrapper only"
        receipt={"scope":scope,"selected":selected,"passed":len(results),"failure":failure,
            "elapsed_seconds":time.perf_counter()-started,"harness_sha256":hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "product_source_sha256":hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
            "compiler_sha256":compiler["sha256"],"compiler":compiler,"commands":RUNS,"results":results}
        (output / "receipt.json").write_text(json.dumps(receipt,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(results,indent=2))

if __name__ == "__main__": main()
