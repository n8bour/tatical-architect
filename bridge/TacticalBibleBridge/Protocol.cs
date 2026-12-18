// TypedValue <-> JSON marshaling and protocol formatting helpers for Tactical Bible Bridge.
using System;
using System.Collections.Concurrent;
using System.Linq;
using System.Text;
using SI.Core;
using SI.Interop;
using DateTime = System.DateTime;

namespace TacticalBibleBridge
{
    public partial class Plugin
    {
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
                    var real = new DynamicNumber(); real.Set(double.Parse(s, inv)); return TypedValue.CreateValueType<DynamicNumber>(real);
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

        static uint Prop(string s)
        {
            if (uint.TryParse(s, out var n)) return n;
            if (s.Length == 4) return (uint)(s[0] << 24 | s[1] << 16 | s[2] << 8 | s[3]);
            throw new Exception("invalid property: " + s);
        }
    }
}
