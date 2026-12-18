// Unity MonoBehaviour main-thread pump and Harmony patches for Tactical Bible Bridge.
using System;
using System.Linq;
using FM.GamePlugin;
using HarmonyLib;
using SI.Core;
using SI.Interop;
using UnityEngine;

namespace TacticalBibleBridge
{
    public class BridgeBehaviour : MonoBehaviour
    {
        public BridgeBehaviour(IntPtr p) : base(p) { }
        void Update()
        {
            int n = 0;
            while (n++ < 200 && Plugin.MainThread.TryDequeue(out var a)) a();
            Plugin.DrainDeferredCloses();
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
