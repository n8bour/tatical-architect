// Tactical Bible Bridge — minimal BepInEx 6 (IL2CPP) plugin for FM27, driven by FM27 Tactical Architect (127.0.0.1:27029).
// Trimmed from FM27Bridge (fm27-assistant, MIT, © 2026 arress03). It knows nothing about tactics: it only
//  - learns the references the FM UI uses (GameInteropSubsystem.OpenChannel / SendEvent),
//  - reads data channels like the UI does (READ),
//  - replays orders to the engine like the menus do (SENDJ / WRITE),
//  - records the orders FM sends (EVENTS) so they can be re-captured after a game patch.
// All FM-specific ids (events, properties, keys) live in the app: crates/core/src/live/fmbridge.rs.
//
// Files:
//   Plugin.cs      — metadata, session caches, reference learning, logging, delayed channel cleanup
//   Protocol.cs    — TypedValue / JSON marshaling and protocol formatting helpers
//   Server.cs      — loopback TCP server, command dispatcher, main-thread runner, channel I/O
//   TreeReader.cs  — SI.Bindable tree reader (`TREE`)
//   Patches.cs     — MonoBehaviour pump and Harmony hooks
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
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using BepInEx;
using BepInEx.Unity.IL2CPP;
using FM.GamePlugin;
using HarmonyLib;
using Il2CppInterop.Runtime;
using SI.Core;
using SI.Interop;
using DateTime = System.DateTime;

namespace TacticalBibleBridge
{
    [BepInPlugin(Guid, "Tactical Bible Bridge", Version)]
    public partial class Plugin : BasePlugin
    {
        public const string Guid = "fm27.tacticalbible.bridge";
        public const string Version = "0.4.6";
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
        internal static readonly ConcurrentQueue<(long DueTicks, SI.Bindable.Bindings.Key Key)> DeferredCloses = new();
        internal static readonly List<string> Events = new();
        internal static volatile bool Recording = true;
        internal static volatile bool Replaying;
        internal static readonly ConcurrentDictionary<string, InteropReference> RefByType = new();
        internal static readonly ConcurrentDictionary<string, string> PairsByType = new();
        internal static readonly ConcurrentDictionary<string, InteropReference> SeenRefs = new();
        internal static readonly ConcurrentDictionary<long, TypedValue> NumCache = new();
        internal static volatile int SessionId;

        static string Dir => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "FM27TacticalBible");
        static string RefsPath => Path.Combine(Dir, "bridge_refs.txt");
        static string LogPath => Path.Combine(Dir, "bridge.log");
        static string SeqPath => Path.Combine(Dir, "bridge_seq.txt");

        internal static readonly Dictionary<ulong, string> UiChannels = new();
        internal static readonly Dictionary<string, (DateTime at, string json)> Tap = new();
        internal static volatile string[] TapTypes = { "SetPiece" };
        internal static volatile bool SeqOn;
        static readonly object SeqLock = new();
        static StreamWriter s_seq;

        internal static readonly Dictionary<ulong, ulong> NodeParent = new();
        internal static readonly Dictionary<string, string> DataVals = new();
        internal static readonly Dictionary<ulong, string> DataTargets = new();
        internal static readonly Dictionary<ulong, string> Pending = new();

        internal static void Seq(string s)
        {
            if (!SeqOn) return;
            try { lock (SeqLock) { if (!SeqOn) return; s_seq ??= new StreamWriter(SeqPath, true, new UTF8Encoding(false)) { AutoFlush = true }; s_seq.WriteLine(DateTime.Now.ToString("HH:mm:ss.fff ") + s); } } catch { }
        }

        static void SetSeq(bool on)
        {
            lock (SeqLock) { SeqOn = on; if (!on) { try { s_seq?.Dispose(); } catch { } s_seq = null; } }
        }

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

        internal static string DK(SI.Bindable.Bindings.DataKey d) => d.Index + ":" + d.Version;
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

        internal static void ScheduleClose(SI.Bindable.Bindings.Key key, int delayMs = 3000)
        {
            DeferredCloses.Enqueue((Environment.TickCount64 + delayMs, key));
        }

        internal static void DrainDeferredCloses(int maxPerFrame = 64)
        {
            long now = Environment.TickCount64;
            int count = DeferredCloses.Count;
            int checkedCount = 0;
            while (checkedCount < count && checkedCount < maxPerFrame && DeferredCloses.TryDequeue(out var item))
            {
                checkedCount++;
                if (now >= item.DueTicks)
                {
                    try { Interop?.CloseChannel(item.Key); Interop?.RemoveNode(item.Key); } catch { }
                }
                else
                {
                    DeferredCloses.Enqueue(item);
                }
            }
        }

        internal static string PairsOf(InteropReference r)
        {
            var ids = r?.m_id; if (ids == null) return "";
            var sb = new StringBuilder();
            for (int i = 0; i < ids.Count; i++) sb.Append(i > 0 ? ";" : "").Append(ids[i].ID).Append('=').Append(ids[i].Value);
            return sb.ToString();
        }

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
                // Some FM.UI references (e.g. SearchReference) have a private parameterless .ctor;
                // fall back to GetUninitializedObject if no default .ctor is available at all.
                Il2CppSystem.Object inst;
                try { inst = Il2CppSystem.Activator.CreateInstance(t, true); }
                catch { inst = Il2CppSystem.Runtime.Serialization.FormatterServices.GetUninitializedObject(t); }
                r = inst.Cast<InteropReference>();
            }
            // id hash computed by the game's own constructor, copied into the object of the right type
            var tmp = new InteropReference(list);
            r.m_id = tmp.m_id;
            r.m_idHash = tmp.m_idHash;
            return r;
        }
    }
}
