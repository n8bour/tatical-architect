// Bindings-tree reader (`TREE`), reading SI.Bindable paths without requiring an open FM screen.
// Binding pattern adapted from FM27AutoTraining (MIT, © 2026 kase93).
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using SI.Core;

namespace TacticalBibleBridge
{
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
}
