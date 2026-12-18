// Tactical Bible Bridge — minimal BepInEx 6 (IL2CPP) plugin for FM27, driven by FM27 Tactical Bible (127.0.0.1:27029).
// Trimmed from FM27Bridge (fm27-assistant, MIT, © 2026 arress03). It knows nothing about tactics: it only
//  - learns the references the FM UI uses (GameInteropSubsystem.OpenChannel / SendEvent),
//  - reads data channels like the UI does (READ),
//  - replays orders to the engine like the menus do (SENDJ / WRITE),
//  - records the orders FM sends (EVENTS) so they can be re-captured after a game patch.
// All FM-specific ids (events, properties, keys) live in the app: src/ui/fmbridge.js.
//
// Protocol: one line = one command, one line = the reply ("OK …" / "ERR …" / "PONG …").
//   PING                                 -> PONG ready | PONG waiting
//   VERSION                              -> OK <plugin version> <FM version>
//   REFS                                 -> OK session=<n> <type>=<k=v;…> | …
//   READ type|pairs|prop ;; …            -> OK <json>\u001e<json>…
//   SENDJ <ev> <type> <pairs|-> <json>   -> OK
//   WRITE type|pairs|prop <json>         -> OK
//   EVENTS                               -> OK <json>\u001e<json>…   (orders recorded since the last call)
//   RECORD 0|1                           -> OK
//   SEQ 0|1                              -> OK   (logs FM's AddNode/OpenChannel/data sequence to bridge_seq.txt)
//   TAP [filter]                         -> OK type|pairs|prop\t<json>\u001e…   (last data FM's own UI received)
//   TAPON <substr,substr…>               -> OK   (reference types the tap keeps; default SetPiece)
//   UIKEYS [filter]                      -> OK <keyHex> <parentHex> type|pairs|prop\u001e…   (channels the FM UI has open)
//   WRITEUI type|-|prop <json>           -> OK   (UpdateChannelData on the UI's own open channel: the FM screen follows)
//   READAT <parentHex|auto> type|pairs|prop ;; …  -> like READ, channels opened under that parent node
//   DATAHOOK 1                           -> OK   (experimental: hooks SetData/SetTarget…; patching them at load crashed FM)
//   DATA [filter]                        -> OK <index:version> <json> targets=<keyHex,…>\u001e…   (UI context data slots)
//   SETDATA <index:version> <json>       -> OK   (changes a UI context data slot, like the FM screen does)
//   TREE <json>                          -> OK <json>\u001e<json>…   (reads the bindings tree from own context nodes, no screen needed)
//        json = {"wait":ms,"nodes":[{"set":[[name,value]…],"bind":[path…],"read":[path…]}…]}; paths are relative to the node.
//        value = "@abs.path" (copy of a tree value), "~rel.path" (copy of a value under the node, after earlier sets),
//        or a typed value in the SENDJ format. One reply array per node; a node is done when every read has materialised
//        or its first read resolves to null (e.g. a week past the plannable horizon).
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using BepInEx;
using BepInEx.Unity.IL2CPP;
using FM.GamePlugin;
using HarmonyLib;
using Il2CppInterop.Runtime;
using SI.Core;
using SI.Interop;
using UnityEngine;
using DateTime = System.DateTime;

namespace TacticalBibleBridge
{
    [BepInPlugin(Guid, "Tactical Bible Bridge", Version)]
    public class Plugin : BasePlugin
    {
        public const string Guid = "fm27.tacticalbible.bridge";
        public const string Version = "0.4.4";
        public const int Port = 27029;
        const uint KeySession = 1198877028;

        const int MaxSeenRefs = 10000;
        const int MaxNumCache = 4096;
        internal const int MaxUiChannels = 20000;
        internal const int MaxNodeParent = 50000;
        const int MaxTapEntries = 1024;
        internal const int MaxDataVals = 10000;
        internal const int MaxDataTargets = 20000;

        internal static readonly object UiLock = new();
        internal static readonly object DataLock = new();
        static readonly object TapLock = new();
        static readonly object PendingLock = new();
        internal static readonly object EventsLock = new();
        static readonly object RefsFileLock = new();

        internal static volatile GameInteropSubsystem Interop;
        internal static readonly ConcurrentQueue<Action> MainThread = new();
        internal static readonly List<string> Events = new();
        internal static volatile bool Recording = true;
        internal static volatile bool Replaying;
        internal static readonly ConcurrentDictionary<string, InteropReference> RefByType = new();   // last object seen per reference type
        internal static readonly ConcurrentDictionary<string, string> PairsByType = new();          // its ids (k=v;k=v)
        internal static readonly ConcurrentDictionary<string, InteropReference> SeenRefs = new();   // "type|pairs" -> real game object
        internal static readonly ConcurrentDictionary<long, TypedValue> NumCache = new();           // game numbers already seen (copies)
        internal static volatile int SessionId;

        static string Dir => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "FM27TacticalBible");
        static string RefsPath => Path.Combine(Dir, "bridge_refs.txt");
        static string LogPath => Path.Combine(Dir, "bridge.log");
        static string SeqPath => Path.Combine(Dir, "bridge_seq.txt");

        // ------------------------------------------------------------ UI channel tap + sequence log
        // The FM UI reads data through channels it opens itself (often under child nodes). Those replies carry the real state
        // (e.g. the set-piece routine), while a channel we open ourselves may get a default. So we remember what the UI got.
        internal static readonly Dictionary<ulong, string> UiChannels = new();   // key -> "type|pairs|prop"
        internal static readonly Dictionary<string, (DateTime at, string json)> Tap = new();
        internal static volatile string[] TapTypes = { "SetPiece" };
        internal static volatile bool SeqOn;
        static readonly object SeqLock = new();
        static StreamWriter s_seq;

        internal static void Seq(string s)
        {
            if (!SeqOn) return;
            try { lock (SeqLock) { if (!SeqOn) return; s_seq ??= new StreamWriter(SeqPath, true, new UTF8Encoding(false)) { AutoFlush = true }; s_seq.WriteLine(DateTime.Now.ToString("HH:mm:ss.fff ") + s); } } catch { }
        }

        static void SetSeq(bool on)
        {
            lock (SeqLock) { SeqOn = on; if (!on) { try { s_seq?.Dispose(); } catch { } s_seq = null; } }
        }

        internal static readonly Dictionary<ulong, ulong> NodeParent = new();   // UI node tree (key -> parent)

        static string Chan(string type, string prop) => type + "|" + prop;
        static string ChanOf(string full) { var p = full.Split('|'); return p.Length == 3 ? Chan(p[0], p[2]) : full; }

        /// <summary>Key of the channel the FM UI has open for this type+property (session-independent), or 0.</summary>
        internal static ulong UiKey(string type, string prop)
        {
            string want = Chan(type, prop.ToString());
            lock (UiLock) foreach (var kv in UiChannels) if (ChanOf(kv.Value) == want) return kv.Key;
            return 0;
        }

        static string UiKeys(string filter)
        {
            lock (UiLock) return string.Join("\u001e", UiChannels.Where(kv => string.IsNullOrEmpty(filter) || kv.Value.Contains(filter))
                .Select(kv => $"{kv.Key:X} {(NodeParent.TryGetValue(kv.Key, out var p) ? p.ToString("X") : "?")} {kv.Value}"));
        }

        internal static string WriteUi(string type, string prop, string json)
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

        // UI context data (AddData/SetData/SetTarget): view state such as attacking/defending lives here
        internal static readonly Dictionary<string, string> DataVals = new();           // "index:version" -> json
        internal static readonly Dictionary<ulong, string> DataTargets = new();         // node key -> "index:version"
        internal static string DK(SI.Bindable.Bindings.DataKey d) => d.Index + ":" + d.Version;

        static string DataDump(string filter)
        {
            lock (DataLock) return string.Join("\u001e", DataVals.Where(kv => string.IsNullOrEmpty(filter) || kv.Value.Contains(filter) || kv.Key == filter)
                .Select(kv => kv.Key + " " + kv.Value + " targets=" + string.Join(",", DataTargets.Where(t => t.Value == kv.Key).Select(t => t.Key.ToString("X")))));
        }

        internal static string SetDataCmd(string dk, string json)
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

        internal static ulong U(SI.Bindable.Bindings.Key k) => SI.Bindable.Bindings.Key.op_Implicit(ref k);

        internal static bool Tapped(string chan)
        {
            var types = TapTypes;
            foreach (var t in types) if (chan.Contains(t)) return true;
            return false;
        }

        internal static void OnUiData(ulong key, TypedValue v)
        {
            string chan;
            lock (UiLock) if (!UiChannels.TryGetValue(key, out chan)) return;
            bool tap = Tapped(chan);
            if (!tap && !SeqOn) return;
            string d;
            try { d = DescribeValue(v, 0); } catch (Exception e) { d = "\"ERR " + Esc(e.Message) + "\""; }
            if (tap)
            {
                lock (TapLock)
                {
                    if (Tap.Count >= MaxTapEntries && !Tap.ContainsKey(chan)) Tap.Clear();
                    Tap[chan] = (DateTime.Now, d);
                }
            }
            if (SeqOn) Seq($"Data {key:X} {chan} {(tap ? d : d.Length > 300 ? d[..300] + "…" : d)}");
        }

        static string TapDump(string filter)
        {
            lock (TapLock) return string.Join("\u001e", Tap.Where(kv => string.IsNullOrEmpty(filter) || kv.Key.Contains(filter))
                .OrderBy(kv => kv.Key).Select(kv => kv.Key + "\t" + kv.Value.at.ToString("HH:mm:ss") + "\t" + kv.Value.json));
        }

        public override void Load()
        {
            try { Directory.CreateDirectory(Dir); } catch { }
            try { if (File.Exists(RefsPath)) foreach (var l in File.ReadAllLines(RefsPath)) { var i = l.IndexOf('\t'); if (i > 0) PairsByType[l[..i]] = l[(i + 1)..]; } } catch { }
            new Harmony(Guid).PatchAll(typeof(Patches));
            try { new Harmony(Guid + ".data").PatchAll(typeof(DataPatches)); }
            catch (Exception e) { Write("data reading unavailable: " + e.Message); }
            AddComponent<BridgeBehaviour>();
            new Thread(Server) { IsBackground = true, Name = "TacticalBibleBridge" }.Start();
            Write($"Tactical Bible Bridge {Version} loaded");
        }

        internal static void Write(string s)
        {
            try { File.AppendAllText(LogPath, DateTime.Now.ToString("HH:mm:ss ") + s + Environment.NewLine); } catch { }
        }

        internal static string PairsOf(InteropReference r)
        {
            var ids = r?.m_id; if (ids == null) return "";
            var sb = new StringBuilder();
            for (int i = 0; i < ids.Count; i++) sb.Append(i > 0 ? ";" : "").Append(ids[i].ID).Append('=').Append(ids[i].Value);
            return sb.ToString();
        }

        // ------------------------------------------------------------ learning references
        static void PurgeSessionCaches()
        {
            SeenRefs.Clear();
            NumCache.Clear();
            RefByType.Clear();
            lock (TapLock) Tap.Clear();
            lock (UiLock)
            {
                UiChannels.Clear();
                NodeParent.Clear();
            }
        }

        internal static void Learn(InteropReference r)
        {
            if (r == null) return;
            try
            {
                string type = r.GetIl2CppType().FullName;
                string pairs = PairsOf(r);
                var ids = r.m_id;
                if (ids != null)
                {
                    for (int i = 0; i < ids.Count; i++)
                    {
                        if (ids[i].ID == KeySession)
                        {
                            int next = ids[i].Value;
                            if (SessionId != 0 && next != 0 && next != SessionId)
                                PurgeSessionCaches();
                            SessionId = next;
                        }
                    }
                }
                RefByType[type] = r;
                if (SeenRefs.Count >= MaxSeenRefs) SeenRefs.Clear();
                SeenRefs[type + "|" + pairs] = r;
                bool isNew = PairsByType.TryAdd(type, pairs);
                if (!isNew) PairsByType[type] = pairs;
                if (isNew)
                {
                    lock (RefsFileLock)
                    {
                        File.WriteAllLines(RefsPath, PairsByType.Select(kv => kv.Key + "\t" + kv.Value));
                    }
                }
            }
            catch { }
        }

        internal static void LearnNumbers(TypedValue v)
        {
            try
            {
                if (v == null || v.IsNull) return;
                var dict = (v.Get() as Il2CppSystem.Object)?.TryCast<Il2CppSystem.Collections.Generic.Dictionary<uint, TypedValue>>();
                if (dict == null) return;
                var e = dict.GetEnumerator();
                while (e.MoveNext())
                {
                    var tv = e.Current.Value;
                    if (tv == null || tv.IsNull || tv.DataType?.FullName != "SI.Core.DynamicNumber") continue;
                    if (long.TryParse(tv.AsString(), out long n) && !NumCache.ContainsKey(n))
                    {
                        if (NumCache.Count >= MaxNumCache) NumCache.Clear();
                        NumCache[n] = TypedValue.CreateCopyFrom(tv);
                    }
                }
            }
            catch { }
        }

        internal static InteropReference BuildRef(string type, string overridePairs = null)
        {
            if (!PairsByType.TryGetValue(type, out var pairs) && overridePairs == null) throw new Exception("unknown reference: " + type);
            pairs = overridePairs ?? pairs;
            var list = new Il2CppSystem.Collections.Generic.List<InteropReference.Pair>();
            var key = new StringBuilder(type).Append('|');
            foreach (var kv in pairs.Split(';', StringSplitOptions.RemoveEmptyEntries))
            {
                var p = kv.Split('=');
                uint k = uint.Parse(p[0]); int val = int.Parse(p[1]);
                if (k == KeySession && SessionId != 0) val = SessionId;
                if (list.Count > 0) key.Append(';');
                key.Append(k).Append('=').Append(val);
                list.Add(new InteropReference.Pair(k, val));
            }
            if (SeenRefs.TryGetValue(key.ToString(), out var real)) return real;
            InteropReference r;
            if (RefByType.TryGetValue(type, out var model)) r = model.MemberwiseClone().Cast<InteropReference>();
            else
            {
                Il2CppSystem.Type t = null;
                try { var mt = System.Type.GetType(type + ", FM.UI"); if (mt != null) t = Il2CppType.From(mt); } catch { }
                t ??= Il2CppSystem.Type.GetType(type + ", FM.UI") ?? throw new Exception("type not found: " + type);
                r = Il2CppSystem.Activator.CreateInstance(t).Cast<InteropReference>();
            }
            // id hash computed by the game's own constructor, copied into the object of the right type
            var tmp = new InteropReference(list);
            r.m_id = tmp.m_id;
            r.m_idHash = tmp.m_idHash;
            return r;
        }

        // ------------------------------------------------------------ values
        /// <summary>Game number: 32-bit when it fits (as the menus send most values), else 64-bit (role bits go up to 2^44).</summary>
        static void SetNum(ref DynamicNumber dn, long n) { if (n >= int.MinValue && n <= int.MaxValue) dn.Set((int)n); else dn.Set(n); }

        internal static TypedValue Number(long n)
        {
            try { var dn = new DynamicNumber(); SetNum(ref dn, n); return TypedValue.CreateValueType<DynamicNumber>(dn); }
            catch (Exception e) { Write("number (method 1): " + e.Message); }
            if (NumCache.TryGetValue(n, out var c)) return TypedValue.CreateCopyFrom(c);
            try
            {
                var any = NumCache.FirstOrDefault().Value;
                if (any != null)
                {
                    var tv = TypedValue.CreateCopyFrom(any);
                    var dn = tv.Get<DynamicNumber>(); SetNum(ref dn, n); tv.SetValue<DynamicNumber>(dn);
                    if (tv.AsString() == n.ToString()) return tv;
                }
            }
            catch (Exception e) { Write("number (method 2): " + e.Message); }
            throw new Exception("number " + n + " unavailable (change this setting once in FM)");
        }

        static readonly ConcurrentDictionary<string, System.Type> s_managed = new();
        static volatile System.Reflection.MethodInfo s_create;

        /// <summary>Typed value built exactly like the game does (Create&lt;T&gt; with the real type): needed for lists and references.</summary>
        internal static TypedValue TypedRef(Il2CppSystem.Object o)
        {
            try
            {
                string n = o.GetIl2CppType().FullName;
                if (!s_managed.TryGetValue(n, out var mt))
                {
                    if (o.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>() != null) mt = typeof(Il2CppSystem.Collections.Generic.List<TypedValue>);
                    else foreach (var a in AppDomain.CurrentDomain.GetAssemblies()) { try { mt = a.GetType(n); } catch { } if (mt != null) break; }
                    s_managed[n] = mt;
                }
                if (mt != null)
                {
                    s_create ??= typeof(TypedValue).GetMethods().First(m => m.Name == "Create" && m.IsGenericMethodDefinition && m.GetParameters().Length == 1);
                    var typed = Activator.CreateInstance(mt, o.Pointer);
                    return (TypedValue)s_create.MakeGenericMethod(mt).Invoke(null, new[] { typed });
                }
            }
            catch (Exception e) { Write("typed value: " + (e.InnerException?.Message ?? e.Message)); }
            return RefValue(o);
        }

        internal static TypedValue RefValue(Il2CppSystem.Object o)
        {
            try { return TypedValue.Create<Il2CppSystem.Object>(o); }
            catch { var v = TypedValue.GetReferenceTypedValue(); v.SetValue(o); return v; }
        }

        internal static string Esc(string s)
        {
            if (s == null) return "";
            var sb = new StringBuilder(s.Length + 8);
            foreach (char ch in s)
            {
                if (ch == '\\') sb.Append("\\\\");
                else if (ch == '"') sb.Append("\\\"");
                else if (ch < ' ') sb.Append("\\u").Append(((int)ch).ToString("x4"));
                else sb.Append(ch);
            }
            return sb.ToString();
        }

        /// <summary>Order description for EVENTS (used to re-capture ids after a patch).</summary>
        internal static string Describe(uint ev, InteropReference r, TypedValue v)
        {
            var sb = new StringBuilder("{\"ev\":").Append(ev);
            try { sb.Append(",\"ref\":\"").Append(Esc(r?.GetIl2CppType()?.FullName)).Append("\",\"pairs\":\"").Append(Esc(PairsOf(r))).Append('"'); } catch { }
            try { sb.Append(",\"vtype\":\"").Append(Esc(v == null || v.IsNull ? "null" : v.DataType?.FullName)).Append('"'); } catch { }
            try { if (v != null && !v.IsNull) sb.Append(",\"rec\":").Append(DescribeValue(v, 0)); } catch (Exception e) { sb.Append(",\"recerr\":\"").Append(Esc(e.Message)).Append('"'); }
            return sb.Append('}').ToString();
        }

        /// <summary>Record ({"type","entries":[[key,type,value]…]}), list ([[type,value]…]), reference ({"type","pairs"}) or plain string.</summary>
        internal static string DescribeValue(TypedValue v, int depth)
        {
            if (v == null || v.IsNull) return "null";
            object o = v.Get();
            if (o is Il2CppSystem.Object io)
            {
                var dict = io.TryCast<Il2CppSystem.Collections.Generic.Dictionary<uint, TypedValue>>();
                if (dict != null && depth < 14)
                {
                    var sb = new StringBuilder("{\"type\":\"" + Esc(io.GetIl2CppType().FullName) + "\",\"entries\":[");
                    bool first = true;
                    var e = dict.GetEnumerator();
                    while (e.MoveNext())
                    {
                        var kv = e.Current;
                        sb.Append(first ? "" : ",").Append('[').Append(kv.Key).Append(",\"").Append(Esc(kv.Value == null || kv.Value.IsNull ? "null" : kv.Value.DataType?.FullName)).Append("\",").Append(DescribeValue(kv.Value, depth + 1)).Append(']');
                        first = false;
                    }
                    return sb.Append("]}").ToString();
                }
                var list = io.TryCast<Il2CppSystem.Collections.Generic.List<TypedValue>>();
                if (list != null && depth < 14)
                {
                    var sb = new StringBuilder("[");
                    for (int i = 0; i < list.Count && i < 400; i++)
                        sb.Append(i > 0 ? "," : "").Append("[\"").Append(Esc(list[i] == null || list[i].IsNull ? "null" : list[i].DataType?.FullName)).Append("\",").Append(DescribeValue(list[i], depth + 1)).Append(']');
                    return sb.Append(']').ToString();
                }
                var r = io.TryCast<InteropReference>();
                if (r != null)
                {
                    var sb = new StringBuilder("{\"type\":\"" + Esc(io.GetIl2CppType().FullName) + "\",\"pairs\":[");
                    var ids = r.m_id;
                    if (ids != null) for (int i = 0; i < ids.Count; i++) sb.Append(i > 0 ? "," : "").Append('[').Append(ids[i].ID).Append(',').Append(ids[i].Value).Append(']');
                    return sb.Append("]}").ToString();
                }
            }
            try
            {
                if (v.DataType?.FullName == "FM.GamePlugin.GameDate")
                {
                    var dt = FM.GamePlugin.GameDate.ToDateTime(v.Get<FM.GamePlugin.GameDate>());
                    return "\"" + dt.Year.ToString("0000") + "-" + dt.Month.ToString("00") + "-" + dt.Day.ToString("00") + "\"";
                }
                if (v.DataType?.FullName == "SI.Core.DateTime" && o is Il2CppSystem.Object dtObj)
                {
                    var siDt = dtObj.TryCast<SI.Core.DateTime>();
                    if (siDt != null) return "\"" + siDt.Data1.ToString(System.Globalization.CultureInfo.InvariantCulture) + "\"";
                }
                if (v.DataType?.FullName == "SI.Core.SmallMessage" && o is Il2CppSystem.Object smObj)
                {
                    var sm = smObj.TryCast<SI.Core.SmallMessage>();
                    if (sm != null)
                    {
                        var buf = sm.GetBuffer();
                        byte[] bytes = buf != null ? (byte[])buf : Array.Empty<byte>();
                        return "\"b64:" + Convert.ToBase64String(bytes) + "\"";
                    }
                }
            }
            catch { }
            return "\"" + Esc(v.AsString()) + "\"";
        }

        // ------------------------------------------------------------ JSON -> game value (same format as DescribeValue)
        internal static TypedValue FromJson(System.Text.Json.JsonElement e)
        {
            if (e.ValueKind == System.Text.Json.JsonValueKind.Object) return ObjectValue(e);
            if (e.ValueKind == System.Text.Json.JsonValueKind.Array)
            {
                if (e.GetArrayLength() == 0 || e[0].ValueKind == System.Text.Json.JsonValueKind.Array) return ListValue(e);
                return Leaf(e[0].GetString(), e[1]);
            }
            return TypedValue.Null;
        }

        static TypedValue ObjectValue(System.Text.Json.JsonElement e)
        {
            if (e.TryGetProperty("pairs", out var ps))
            {
                string pairs = string.Join(";", ps.EnumerateArray().Select(p => p[0].GetUInt32() + "=" + p[1].GetInt32()));
                return TypedRef(BuildRef(e.GetProperty("type").GetString(), pairs));
            }
            string type = e.GetProperty("type").GetString();
            Il2CppSystem.Object obj = type == "SI.Core.Record" ? new SI.Core.Record() : new SI.Bindable.DynamicReference();
            var dict = obj.Cast<Il2CppSystem.Collections.Generic.Dictionary<uint, TypedValue>>();
            foreach (var en in e.GetProperty("entries").EnumerateArray())
            {
                var val = en[2];
                dict[en[0].GetUInt32()] = val.ValueKind == System.Text.Json.JsonValueKind.Object ? ObjectValue(val)
                    : val.ValueKind == System.Text.Json.JsonValueKind.Array ? ListValue(val) : Leaf(en[1].GetString(), val);
            }
            return RefValue(obj);
        }

        static TypedValue ListValue(System.Text.Json.JsonElement e)
        {
            var list = new Il2CppSystem.Collections.Generic.List<TypedValue>();
            foreach (var it in e.EnumerateArray())
                list.Add(it[1].ValueKind == System.Text.Json.JsonValueKind.Object ? ObjectValue(it[1]) : Leaf(it[0].GetString(), it[1]));
            return TypedRef(list);
        }

        static TypedValue Leaf(string t, System.Text.Json.JsonElement v)
        {
            string s = v.ValueKind == System.Text.Json.JsonValueKind.String ? v.GetString() : v.GetRawText();
            var inv = System.Globalization.CultureInfo.InvariantCulture;
            switch (t)
            {
                case "null": return TypedValue.Null;
                case "SI.Bindable.NullReference": return RefValue(SI.Bindable.NullReference.Instance);
                case "SI.Core.DynamicNumber":
                    if (long.TryParse(s, System.Globalization.NumberStyles.Integer, inv, out var whole)) return Number(whole);
                    var real = new DynamicNumber(); real.Set(double.Parse(s, inv)); return TypedValue.CreateValueType<DynamicNumber>(real);   // decimals (e.g. pitch coordinates)
                case "System.String": return TypedValue.Create(s);
                case "System.Boolean": return TypedValue.Create(s.Equals("true", StringComparison.OrdinalIgnoreCase));
                case "System.Int32": return TypedValue.Create(int.Parse(s));
                case "System.UInt32": return TypedValue.Create(uint.Parse(s));
                case "System.Int64": return TypedValue.Create(long.Parse(s));
                case "System.Single": return TypedValue.Create(float.Parse(s, inv));
                case "System.Double": return TypedValue.Create(double.Parse(s, inv));
                case "FM.GamePlugin.GameDate":
                    var d = DateTime.Parse(s, inv);
                    return TypedValue.CreateValueType<FM.GamePlugin.GameDate>(new FM.GamePlugin.GameDate(new Il2CppSystem.DateTime(d.Year, d.Month, d.Day)));
                case "SI.Core.DateTime":
                {
                    long data1 = long.TryParse(s, System.Globalization.NumberStyles.Integer, inv, out var parsedData1)
                        ? parsedData1
                        : DateTime.Parse(s, inv, System.Globalization.DateTimeStyles.RoundtripKind).Ticks / 10_000L;
                    byte[] raw = new byte[16];
                    Buffer.BlockCopy(BitConverter.GetBytes(data1), 0, raw, 0, 8);
                    var ilArr = new Il2CppInterop.Runtime.InteropTypes.Arrays.Il2CppStructArray<byte>(raw);
                    var ms = new Il2CppSystem.IO.MemoryStream(ilArr);
                    var br = new Il2CppSystem.IO.BinaryReader(ms);
                    var siDt = new SI.Core.DateTime(br);
                    siDt._Data1_k__BackingField = data1;
                    return TypedValue.Create<SI.Core.DateTime>(siDt);
                }
                case "SI.Core.SmallMessage":
                {
                    string b64 = s.StartsWith("b64:", StringComparison.Ordinal) ? s.Substring(4) : s;
                    byte[] raw = string.IsNullOrEmpty(b64) ? Array.Empty<byte>() : Convert.FromBase64String(b64);
                    var ilArr = new Il2CppInterop.Runtime.InteropTypes.Arrays.Il2CppStructArray<byte>(raw);
                    var sm = new SI.Core.SmallMessage(ilArr);
                    sm.m_isLocal = true;
                    sm.m_byteOrdering = SI.Core.ByteOrdering.LittleEndianOrdering;
                    return TypedValue.Create<SI.Core.SmallMessage>(sm);
                }
                default: throw new Exception("unsupported value type: " + t);
            }
        }

        // ------------------------------------------------------------ commands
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

        internal static readonly Dictionary<ulong, string> Pending = new();
        static ulong NextKey = 0xFB29000000000001UL;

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
            // close the channel a bit later, once the engine has processed the write
            new Thread(() => { Thread.Sleep(3000); MainThread.Enqueue(() => { try { Interop.CloseChannel(k); Interop.RemoveNode(k); } catch { } }); }) { IsBackground = true }.Start();
            Write($"wrote {type} [{PairsOf(r)}] {prop}");
            return "OK";
        }

        static uint Prop(string s)
        {
            if (uint.TryParse(s, out var n)) return n;
            if (s.Length == 4) return (uint)(s[0] << 24 | s[1] << 16 | s[2] << 8 | s[3]);
            throw new Exception("invalid property: " + s);
        }

        static string FmVersion()
        {
            try { return Application.version; } catch { return "?"; }
        }

        static readonly object HandleLock = new();
        static bool s_dataHooked;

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

        internal static string RunOnMain(Func<string> f, int timeoutMs = 10000)
        {
            string res = "ERR timeout";
            using var done = new ManualResetEventSlim();
            MainThread.Enqueue(() => { try { res = f(); } catch (Exception e) { res = "ERR " + e.Message; } finally { done.Set(); } });
            done.Wait(timeoutMs);
            return res;
        }

        // ------------------------------------------------------------ local server (loopback only)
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

    /// <summary>
    /// Reads the SI.Bindable tree through own context nodes (manager, team, date…), the way FM's own screens resolve
    /// their data, so a training week can be read for any date without its screen open.
    /// Binding pattern adapted from FM27AutoTraining (MIT, © 2026 kase93).
    /// </summary>
    static class TreeReader
    {
        const string Root = "tbb.tree";
        const int DefaultWaitMs = 2000;
        const int MaxWaitMs = 10000;
        const int MaxNodes = 16;
        static int s_seq;

        sealed class Node
        {
            public string Path;
            public List<(string Name, System.Text.Json.JsonElement Value)> Sets;
            public string[] Binds;
            public string[] Reads;
            public int NextSet;
            public TypedValue[] Values;
            public bool Done;
        }

        sealed class Bound
        {
            public SI.Bindable.Bindings.Key Key;
            public SI.Bindable.Bindings.ValueChangedCallback Callback;
        }

        static void OnChange(SI.Bindable.Bindings.Key key, TypedValue value) { }

        static Il2CppSystem.ReadOnlySpan<char> Span(string path) => Il2CppSystem.MemoryExtensions.AsSpan(path);

        internal static string Read(string json)
        {
            if (Plugin.Interop == null) return "ERR FM not ready yet";
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var spec = doc.RootElement;
            int waitMs = spec.TryGetProperty("wait", out var w) ? Math.Clamp(w.GetInt32(), 0, MaxWaitMs) : DefaultWaitMs;
            var nodes = spec.GetProperty("nodes").EnumerateArray().Select(ParseNode).ToList();
            if (nodes.Count == 0 || nodes.Count > MaxNodes) return "ERR TREE takes 1.." + MaxNodes + " nodes";

            var bound = new Dictionary<string, Bound>();
            SI.Bindable.Bindings tree = null;
            string err = Plugin.RunOnMain(() =>
            {
                if (!SI.Core.GameSubsystems.TryGet(out SI.Bindable.BindingSubsystem b) || b == null) return "ERR bindings not available";
                tree = b;
                foreach (var n in nodes) Step(tree, n, bound);
                return "OK";
            });
            if (err != "OK") { Teardown(tree, nodes, bound); return err; }

            var sw = System.Diagnostics.Stopwatch.StartNew();
            while (sw.ElapsedMilliseconds < waitMs && nodes.Any(n => !n.Done))
            {
                Thread.Sleep(30);
                Plugin.RunOnMain(() => { foreach (var n in nodes) if (!n.Done) Step(tree, n, bound); return "OK"; });
            }

            string reply = Plugin.RunOnMain(() => string.Join("\u001e", nodes.Select(n =>
                "[" + string.Join(",", n.Values.Select(v => v == null ? "null" : Plugin.DescribeValue(v, 0))) + "]")));
            Teardown(tree, nodes, bound);
            return reply;
        }

        static Node ParseNode(System.Text.Json.JsonElement e)
        {
            string[] Strings(string prop) => e.TryGetProperty(prop, out var a) ? a.EnumerateArray().Select(x => x.GetString()).ToArray() : Array.Empty<string>();
            var sets = e.TryGetProperty("set", out var s)
                ? s.EnumerateArray().Select(x => (x[0].GetString(), x[1].Clone())).ToList()
                : new List<(string, System.Text.Json.JsonElement)>();
            var reads = Strings("read");
            return new Node { Path = Root + "." + (++s_seq), Sets = sets, Binds = Strings("bind"), Reads = reads, Values = new TypedValue[reads.Length] };
        }

        /// <summary>One main-thread pass: apply the sets that can resolve (in order), then bind and read.</summary>
        static void Step(SI.Bindable.Bindings tree, Node n, Dictionary<string, Bound> bound)
        {
            while (n.NextSet < n.Sets.Count)
            {
                var (name, value) = n.Sets[n.NextSet];
                var resolved = Resolve(tree, n, value, bound);
                if (resolved == null) return;
                var span = Span(n.Path + "." + name);
                var key = tree.Create(ref span, (SI.Bindable.Bindings.NodeFlags)0);
                tree.Set(ref key, resolved, (SI.Bindable.Bindings.SetFlags)0);
                n.NextSet++;
            }

            foreach (var path in n.Binds) Get(tree, n.Path + "." + path, bound);
            bool all = true;
            for (int i = 0; i < n.Reads.Length; i++)
            {
                n.Values[i] = Get(tree, n.Path + "." + n.Reads[i], bound);
                if (n.Values[i] == null) all = false;
            }
            n.Done = all || (n.Values.Length > 0 && n.Values[0] != null && n.Values[0].IsNull);
        }

        static TypedValue Resolve(SI.Bindable.Bindings tree, Node n, System.Text.Json.JsonElement value, Dictionary<string, Bound> bound)
        {
            if (value.ValueKind != System.Text.Json.JsonValueKind.String) return Plugin.FromJson(value);
            string s = value.GetString();
            if (s.StartsWith("@")) return Copy(Get(tree, s.Substring(1), bound));
            if (s.StartsWith("~")) return Copy(Get(tree, n.Path + "." + s.Substring(1), bound));
            throw new Exception("TREE value must be @path, ~path or a typed value: " + s);
        }

        static TypedValue Copy(TypedValue v) => v == null || v.IsNull ? null : TypedValue.CreateCopyFrom(v);

        /// <summary>Binds a path once (binding is what makes FM materialise it) and reads it; null while pending.</summary>
        static TypedValue Get(SI.Bindable.Bindings tree, string path, Dictionary<string, Bound> bound)
        {
            try
            {
                if (!bound.TryGetValue(path, out var b))
                {
                    var span = Span(path);
                    SI.Bindable.Bindings.ValueChangedCallback cb = (Action<SI.Bindable.Bindings.Key, TypedValue>)OnChange;
                    b = new Bound { Key = tree.Bind(ref span, tree, cb), Callback = cb };
                    bound[path] = b;
                }
                var key = b.Key;
                return tree.Get(ref key);
            }
            catch { return null; }
        }

        static void Teardown(SI.Bindable.Bindings tree, List<Node> nodes, Dictionary<string, Bound> bound)
        {
            if (tree == null) return;
            Plugin.RunOnMain(() =>
            {
                foreach (var b in bound.Values) try { var k = b.Key; tree.Unbind(ref k, b.Callback); } catch { }
                foreach (var n in nodes) try { var span = Span(n.Path); var k = tree.Create(ref span, (SI.Bindable.Bindings.NodeFlags)0); tree.Remove(ref k); } catch { }
                return "OK";
            });
        }
    }

    public class BridgeBehaviour : MonoBehaviour
    {
        public BridgeBehaviour(IntPtr p) : base(p) { }
        void Update()
        {
            int n = 0;
            while (n++ < 200 && Plugin.MainThread.TryDequeue(out var a)) a();
        }
    }

    static class DataPatches
    {
        static bool s_warned;

        [HarmonyPrefix]
        [HarmonyPatch(typeof(FM.UI.InteropDataHandler), nameof(FM.UI.InteropDataHandler.OnChannelDataChanged))]
        static void OnChannelDataChanged(Il2CppSystem.ReadOnlySpan<ulong> __0, Il2CppSystem.ReadOnlySpan<uint> __1, Il2CppSystem.Collections.Generic.List<TypedValue> __2, Il2CppSystem.ReadOnlySpan<long> __3)
        {
            try
            {
                if (__2 == null) return;
                var keys = __0.ToArray();
                int n = Math.Min(keys.Length, __2.Count);
                for (int i = 0; i < n; i++) { Plugin.OnData(keys[i], __2[i]); Plugin.OnUiData(keys[i], __2[i]); }
            }
            catch (Exception e) { if (!s_warned) { s_warned = true; Plugin.Write("data reading: " + e.Message); } }
        }
    }

    static class Patches
    {
        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.OpenChannel))]
        static void OpenChannel(GameInteropSubsystem __instance, InteropReference __0, SI.Bindable.Reference.Core.PropertyID __1, SI.Bindable.Bindings.Key __2)
        {
            Plugin.Interop ??= __instance;
            Plugin.Learn(__0);
            try
            {
                ulong k = Plugin.U(__2);
                string chan = __0.GetIl2CppType().FullName + "|" + Plugin.PairsOf(__0) + "|" + __1.ID;
                if (k >> 48 != 0xFB29)
                {
                    lock (Plugin.UiLock)
                    {
                        if (Plugin.UiChannels.Count >= Plugin.MaxUiChannels && !Plugin.UiChannels.ContainsKey(k))
                            Plugin.UiChannels.Clear();
                        Plugin.UiChannels[k] = chan;   // 0xFB29… = bridge keys, not the UI
                    }
                }
                Plugin.Seq($"OpenChannel {k:X} {chan}");
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.CloseChannel))]
        static void CloseChannel(SI.Bindable.Bindings.Key __0)
        {
            try { ulong k = Plugin.U(__0); lock (Plugin.UiLock) Plugin.UiChannels.Remove(k); Plugin.Seq($"CloseChannel {k:X}"); } catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.AddNode))]
        static void AddNode(SI.Bindable.Bindings.Key __0, SI.Bindable.Bindings.Key __1, SI.Bindable.Reference.Core.PropertyID __2)
        {
            try
            {
                ulong k = Plugin.U(__0), p = Plugin.U(__1);
                lock (Plugin.UiLock)
                {
                    if (Plugin.NodeParent.Count >= Plugin.MaxNodeParent && !Plugin.NodeParent.ContainsKey(k))
                        Plugin.NodeParent.Clear();
                    Plugin.NodeParent[k] = p;
                }
                Plugin.Seq($"AddNode {k:X} parent={p:X} prop={__2.ID}");
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.UpdateChannelData))]
        static void UpdateChannelData(SI.Bindable.Bindings.Key __0, TypedValue __1)
        {
            if (Plugin.Replaying) return;
            try
            {
                ulong k = Plugin.U(__0);
                string chan; lock (Plugin.UiLock) Plugin.UiChannels.TryGetValue(k, out chan);
                string d = Plugin.DescribeValue(__1, 0);
                Plugin.Seq($"Update {k:X} {chan ?? "?"} {d}");
                if (!Plugin.Recording || chan == null) return;
                var parts = chan.Split('|');
                var rec = "{\"upd\":" + parts[2] + ",\"ref\":\"" + Plugin.Esc(parts[0]) + "\",\"pairs\":\"" + Plugin.Esc(parts[1]) + "\",\"rec\":" + d + "}";
                lock (Plugin.EventsLock) { Plugin.Events.Add(rec); if (Plugin.Events.Count > 500) Plugin.Events.RemoveAt(0); }
            }
            catch (Exception e) { Plugin.Write("update record error: " + e.Message); }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.RemoveNode))]
        static void RemoveNode(SI.Bindable.Bindings.Key __0)
        {
            try { ulong k = Plugin.U(__0); lock (Plugin.UiLock) Plugin.NodeParent.Remove(k); Plugin.Seq($"RemoveNode {k:X}"); } catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.SendEvent))]
        static void SendEvent(GameInteropSubsystem __instance, uint __0, InteropReference __1, TypedValue __2)
        {
            Plugin.Interop ??= __instance;
            if (Plugin.Replaying) return;
            try
            {
                Plugin.Learn(__1);
                Plugin.LearnNumbers(__2);
                if (!Plugin.Recording && !Plugin.SeqOn) return;
                var d = Plugin.Describe(__0, __1, __2);
                Plugin.Seq("SendEvent " + d);
                if (!Plugin.Recording) return;
                lock (Plugin.EventsLock) { Plugin.Events.Add(d); if (Plugin.Events.Count > 500) Plugin.Events.RemoveAt(0); }
            }
            catch (Exception e) { Plugin.Write("record error: " + e.Message); }
        }
    }

    /// <summary>UI context data hooks (SetData/AddData/ReleaseData/SetTarget/SendSicoreEvent). NOT patched at startup:
    /// patching them at load crashed FM27 before the main menu (0.4.0). Applied only by the DATAHOOK 1 command.</summary>
    static class ContextPatches
    {
        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.SetData))]
        static void SetData(SI.Bindable.Bindings.DataKey __0, TypedValue __1)
        {
            try
            {
                string k = Plugin.DK(__0), d = Plugin.DescribeValue(__1, 0);
                lock (Plugin.DataLock)
                {
                    if (Plugin.DataVals.Count >= Plugin.MaxDataVals && !Plugin.DataVals.ContainsKey(k))
                        Plugin.DataVals.Clear();
                    Plugin.DataVals[k] = d;
                }
                Plugin.Seq($"SetData {k} {(d.Length > 600 ? d[..600] + "…" : d)}");
                if (Plugin.Replaying || !Plugin.Recording) return;
                lock (Plugin.EventsLock) { Plugin.Events.Add("{\"setdata\":\"" + k + "\",\"rec\":" + (d.Length > 4000 ? "\"…\"" : d) + "}"); if (Plugin.Events.Count > 500) Plugin.Events.RemoveAt(0); }
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.AddData))]
        static void AddData(SI.Bindable.Bindings.DataKey __0)
        {
            try
            {
                string k = Plugin.DK(__0);
                lock (Plugin.DataLock)
                {
                    if (Plugin.DataVals.Count >= Plugin.MaxDataVals && !Plugin.DataVals.ContainsKey(k))
                        Plugin.DataVals.Clear();
                    Plugin.DataVals[k] = "null";
                }
                Plugin.Seq($"AddData {k}");
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.ReleaseData))]
        static void ReleaseData(SI.Bindable.Bindings.DataKey __0)
        {
            try
            {
                string k = Plugin.DK(__0);
                lock (Plugin.DataLock) { Plugin.DataVals.Remove(k); foreach (var t in Plugin.DataTargets.Where(t => t.Value == k).Select(t => t.Key).ToList()) Plugin.DataTargets.Remove(t); }
                Plugin.Seq($"ReleaseData {k}");
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.SetTarget))]
        static void SetTarget(SI.Bindable.Bindings.Key __0, SI.Bindable.Bindings.DataKey __1)
        {
            try
            {
                ulong k = Plugin.U(__0); string d = Plugin.DK(__1);
                lock (Plugin.DataLock)
                {
                    if (Plugin.DataTargets.Count >= Plugin.MaxDataTargets && !Plugin.DataTargets.ContainsKey(k))
                        Plugin.DataTargets.Clear();
                    Plugin.DataTargets[k] = d;
                }
                Plugin.Seq($"SetTarget {k:X} -> {d}");
            }
            catch { }
        }

        [HarmonyPrefix]
        [HarmonyPatch(typeof(GameInteropSubsystem), nameof(GameInteropSubsystem.SendSicoreEvent))]
        static void SendSicoreEvent(uint __0)
        {
            try
            {
                Plugin.Seq($"SendSicoreEvent {__0}");
                if (Plugin.Replaying || !Plugin.Recording) return;
                lock (Plugin.EventsLock) { Plugin.Events.Add("{\"sicore\":" + __0 + "}"); if (Plugin.Events.Count > 500) Plugin.Events.RemoveAt(0); }
            }
            catch { }
        }

    }
}
