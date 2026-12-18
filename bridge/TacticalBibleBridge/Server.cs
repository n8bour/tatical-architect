// Loopback TCP server, command dispatcher, safe main-thread execution, and channel commands.
using System;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using HarmonyLib;
using SI.Core;
using UnityEngine;
using DateTime = System.DateTime;

namespace TacticalBibleBridge
{
    public partial class Plugin
    {
        static ulong NextKey = 0xFB29000000000001UL;
        static readonly object HandleLock = new();
        static bool s_dataHooked;

        static string WriteUi(string type, string prop, string json)
        {
            if (Interop == null) return "ERR FM not ready yet";
            ulong key = UiKey(type, Prop(prop).ToString());
            if (key == 0) return "ERR the FM screen has no open channel for " + type + " " + prop;
            TypedValue v;
            using (var doc = System.Text.Json.JsonDocument.Parse(json)) v = FromJson(doc.RootElement);
            Replaying = true;
            try { Interop.UpdateChannelData(new SI.Bindable.Bindings.Key(key), v); }
            finally { Replaying = false; }
            Write($"wrote (ui {key:X}) {type} {prop}");
            return "OK";
        }

        static string DataDump(string filter)
        {
            lock (DataLock) return string.Join("\u001e", DataVals.Where(kv => string.IsNullOrEmpty(filter) || kv.Value.Contains(filter) || kv.Key == filter)
                .Select(kv => kv.Key + " " + kv.Value + " targets=" + string.Join(",", DataTargets.Where(t => t.Value == kv.Key).Select(t => t.Key.ToString("X")))));
        }

        static string SetDataCmd(string dk, string json)
        {
            if (Interop == null) return "ERR FM not ready yet";
            var p = dk.Split(':');
            var key = new SI.Bindable.Bindings.DataKey { Index = int.Parse(p[0]), Version = uint.Parse(p[1]) };
            TypedValue v;
            using (var doc = System.Text.Json.JsonDocument.Parse(json)) v = FromJson(doc.RootElement);
            Replaying = true;
            try { Interop.SetData(key, v); }
            finally { Replaying = false; }
            Write($"set data {dk}");
            return "OK";
        }

        static string TapDump(string filter)
        {
            lock (TapLock) return string.Join("\u001e", Tap.Where(kv => string.IsNullOrEmpty(filter) || kv.Key.Contains(filter))
                .OrderBy(kv => kv.Key).Select(kv => kv.Key + "\t" + kv.Value.at.ToString("HH:mm:ss") + "\t" + kv.Value.json));
        }

        internal static string SendJson(uint ev, string refType, string pairs, string json)
        {
            if (Interop == null) return "ERR FM not ready yet";
            var r = BuildRef(refType, pairs == "-" ? null : pairs);
            TypedValue v;
            using (var doc = System.Text.Json.JsonDocument.Parse(json)) v = FromJson(doc.RootElement);
            Replaying = true;
            try { Interop.SendEvent(ev, r, v); }
            finally { Replaying = false; }
            Write($"sent {ev} {refType} [{PairsOf(r)}]");
            return "OK";
        }

        internal static void OnData(ulong key, TypedValue v)
        {
            lock (PendingLock) if (!Pending.ContainsKey(key)) return;
            string d;
            try { d = DescribeValue(v, 0); } catch (Exception e) { d = "\"ERR " + Esc(e.Message) + "\""; }
            lock (PendingLock) if (Pending.ContainsKey(key)) Pending[key] = d;
        }

        internal static string Read(string[] reqs, int timeoutMs = 4000, string at = null)
        {
            if (Interop == null) return "ERR FM not ready yet";
            var keys = new ulong[reqs.Length];
            var err = new string[reqs.Length];
            RunOnMain(() =>
            {
                for (int i = 0; i < reqs.Length; i++)
                {
                    try
                    {
                        var q = reqs[i].Split('|');
                        var r = BuildRef(q[0], q[1] == "-" ? null : q[1]);
                        ulong key = NextKey++;
                        lock (PendingLock) Pending[key] = null;
                        keys[i] = key;
                        var pid = new SI.Bindable.Reference.Core.PropertyID(Prop(q[2]));
                        var k = new SI.Bindable.Bindings.Key(key);
                        var parent = SI.Bindable.Bindings.RootKey;
                        if (at == "auto")
                        {
                            ulong ui = UiKey(q[0], Prop(q[2]).ToString()), p = 0;
                            if (ui != 0) lock (UiLock) NodeParent.TryGetValue(ui, out p);
                            if (p != 0) parent = new SI.Bindable.Bindings.Key(p);
                        }
                        else if (at != null) parent = new SI.Bindable.Bindings.Key(Convert.ToUInt64(at, 16));
                        Interop.AddNode(k, parent, pid);
                        Interop.OpenChannel(r, pid, k);
                    }
                    catch (Exception e) { err[i] = "ERR " + e.Message; }
                }
                return "OK";
            });
            var sw = System.Diagnostics.Stopwatch.StartNew();
            while (sw.ElapsedMilliseconds < timeoutMs)
            {
                bool all = true;
                lock (PendingLock) for (int i = 0; i < keys.Length; i++) if (keys[i] != 0 && Pending.TryGetValue(keys[i], out var val) && val == null) { all = false; break; }
                if (all) break;
                Thread.Sleep(30);
            }
            var res = new string[reqs.Length];
            lock (PendingLock)
                for (int i = 0; i < keys.Length; i++)
                {
                    if (keys[i] == 0) { res[i] = err[i]; continue; }
                    res[i] = (Pending.TryGetValue(keys[i], out var val) ? val : null) ?? "ERR no reply";
                    Pending.Remove(keys[i]);
                }
            RunOnMain(() => { foreach (var k in keys) if (k != 0) try { var kk = new SI.Bindable.Bindings.Key(k); Interop.CloseChannel(kk); Interop.RemoveNode(kk); } catch { } return "OK"; });
            return string.Join("\u001e", res);
        }

        internal static string WriteChannel(string type, string pairs, string prop, string json)
        {
            if (Interop == null) return "ERR FM not ready yet";
            var r = BuildRef(type, pairs == "-" ? null : pairs);
            var pid = new SI.Bindable.Reference.Core.PropertyID(Prop(prop));
            var k = new SI.Bindable.Bindings.Key(NextKey++);
            Interop.AddNode(k, SI.Bindable.Bindings.RootKey, pid);
            Interop.OpenChannel(r, pid, k);
            TypedValue v;
            using (var doc = System.Text.Json.JsonDocument.Parse(json)) v = FromJson(doc.RootElement);
            Replaying = true;
            try { Interop.UpdateChannelData(k, v); }
            finally { Replaying = false; }
            // Close the channel later on the Unity main thread without spawning a thread per write.
            ScheduleClose(k, 3000);
            Write($"wrote {type} [{PairsOf(r)}] {prop}");
            return "OK";
        }

        static string FmVersion()
        {
            try { return Application.version; } catch { return "?"; }
        }

        static string Handle(string cmd)
        {
            var parts = cmd.Split(' ', 2);
            switch (parts[0].ToUpperInvariant())
            {
                case "PING": return Interop != null ? "PONG ready" : "PONG waiting";
                case "VERSION": return "OK " + Version + " " + FmVersion();
                case "REFS": return "OK session=" + SessionId + " " + string.Join(" | ", PairsByType.Select(kv => kv.Key + "=" + kv.Value));
                case "EVENTS": lock (EventsLock) { var s = string.Join("\u001e", Events); Events.Clear(); return "OK " + s; }
                case "RECORD": Recording = parts.Length > 1 && parts[1] == "1"; return "OK";
                case "SEQ": SetSeq(parts.Length > 1 && parts[1] == "1"); return "OK " + SeqPath;
                case "UIKEYS": return "OK " + UiKeys(parts.Length > 1 ? parts[1].Trim() : null);
                case "WRITEUI":
                    var up = parts[1].Split(' ', 2); var uq = up[0].Split('|');
                    return RunOnMain(() => WriteUi(uq[0], uq[2], up[1]));
                case "READAT":
                    var ra = parts[1].Split(' ', 2);
                    return "OK " + Read(ra[1].Split(";;", StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries), 4000, ra[0]);
                case "DATAHOOK":
                    if (parts.Length < 2 || parts[1] != "1") return "ERR use DATAHOOK 1 (experimental: may crash FM)";
                    if (s_dataHooked) return "OK already";
                    return RunOnMain(() => { new Harmony(Guid + ".context").PatchAll(typeof(ContextPatches)); s_dataHooked = true; Write("context data hooks on"); return "OK"; });
                case "DATA": return "OK " + DataDump(parts.Length > 1 ? parts[1].Trim() : null);
                case "SETDATA":
                    var sd = parts[1].Split(' ', 2);
                    return RunOnMain(() => SetDataCmd(sd[0], sd[1]));
                case "TAP": return "OK " + TapDump(parts.Length > 1 ? parts[1].Trim() : null);
                case "TAPON": TapTypes = (parts.Length > 1 ? parts[1] : "SetPiece").Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries); lock (TapLock) Tap.Clear(); return "OK";
                case "READ": return "OK " + Read(parts[1].Split(";;", StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
                case "TREE": return "OK " + TreeReader.Read(parts[1]);
                case "SENDJ":
                    var sj = parts[1].Split(' ', 4);
                    return RunOnMain(() => SendJson(uint.Parse(sj[0]), sj[1], sj[2], sj[3]));
                case "WRITE":
                    var wp = parts[1].Split(' ', 2);
                    var wq = wp[0].Split('|');
                    return RunOnMain(() => WriteChannel(wq[0], wq[1], wq[2], wp[1]));
                case "ECHO":
                    return RunOnMain(() =>
                    {
                        using var doc = System.Text.Json.JsonDocument.Parse(parts[1]);
                        var tv = FromJson(doc.RootElement);
                        return "OK " + (tv == null || tv.IsNull ? "null" : (tv.DataType?.FullName ?? "?")) + " | " + DescribeValue(tv, 0);
                    });
                default: return "ERR unknown command";
            }
        }

        // Reference-counted gate so ManualResetEventSlim is disposed strictly after both waiter and worker finish.
        sealed class MainThreadCall
        {
            public readonly ManualResetEventSlim Done = new();
            public string Result = "ERR timeout";
            int _remaining = 2;

            public void Release()
            {
                if (Interlocked.Decrement(ref _remaining) == 0)
                    Done.Dispose();
            }
        }

        internal static string RunOnMain(Func<string> f, int timeoutMs = 10000)
        {
            var call = new MainThreadCall();
            MainThread.Enqueue(() =>
            {
                try { call.Result = f(); }
                catch (Exception e) { call.Result = "ERR " + e.Message; }
                finally
                {
                    try { call.Done.Set(); }
                    finally { call.Release(); }
                }
            });
            try
            {
                return call.Done.Wait(timeoutMs) ? call.Result : "ERR timeout";
            }
            finally
            {
                call.Release();
            }
        }

        static void Server()
        {
            TcpListener l;
            try { l = new TcpListener(IPAddress.Loopback, Port); l.Start(); }
            catch (Exception e) { Write($"port {Port} unavailable: " + e.Message); return; }
            while (true)
            {
                try { var c = l.AcceptTcpClient(); new Thread(() => Client(c)) { IsBackground = true }.Start(); }
                catch (Exception e) { Write("server: " + e.Message); Thread.Sleep(500); }
            }
        }

        static void Client(TcpClient c)
        {
            try
            {
                using (c)
                using (var s = c.GetStream())
                using (var rd = new StreamReader(s, Encoding.UTF8))
                using (var wr = new StreamWriter(s, new UTF8Encoding(false)) { AutoFlush = true, NewLine = "\n" })
                {
                    string line;
                    while ((line = rd.ReadLine()) != null)
                    {
                        string reply;
                        try { lock (HandleLock) reply = Handle(line.Trim()); } catch (Exception e) { reply = "ERR " + e.Message; }
                        wr.WriteLine(reply.Replace("\r", " ").Replace("\n", " "));
                    }
                }
            }
            catch { }
        }
    }
}
