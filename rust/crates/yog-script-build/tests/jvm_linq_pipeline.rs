mod support;

#[test]
fn same_authored_primitive_queries_match_jvm_and_reference() {
    let Some(result) = support::run(
        &[(
            "PrimitiveQueries.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveQueries.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn effectful_and_potentially_throwing_queries_keep_general_jvm_semantics() {
    let Some(result) = support::run(
        &[(
            "PipelineEffects.ys",
            include_str!("fixtures/native_linq_pipeline/PipelineEffects.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var query = new t.PipelineEffectsScript.PipelineEffects();
            if (query.Visits(new int[]{-3, 0, 4, 5}) != 3) return "Any visited too much";
            if (query.Visits(new int[]{-3, 0}) != -2) return "missing visits";
            if (query.CountDivided(new int[]{0, 1, 2}, 1) != 3) return "wrong count";
            if(query.MixedDivided(new long[]{1,2,3},2)!=3)return "mixed division count";
            try{query.MixedDivided(new long[]{1},0);return "mixed division skipped";}catch(ArithmeticException expected){}
            if(query.MixedVisits(new long[]{-3,0,9,10},2)!=3||query.MixedVisits(new long[]{-3,0},2)!=-2)return "mixed visits";
            if (query.AllVisits(new int[]{3, 0, 4}) != -2 || query.AllVisits(new int[]{2, 3}) != 2) return "All effects";
            if (query.FirstVisits(new int[]{-3, 0, 4, 5}) != 7) return "First effects";
            if (query.LastVisits(new int[]{-3, 0, 4, 5}) != 9) return "Last effects";
            if (query.LastVisits(new int[]{5, -1, -3}) != 8) return "Last visits tail";
            try { query.LastDivided(new int[]{1, 2}, 0); return "Last fault skipped"; }
            catch (ArithmeticException expected) {}
            if (query.SingleVisits(new int[]{-3, 0, 4, -5}) != 8) return "Single effects";
            try { query.SingleDivided(new int[]{1, 2, 0}); return "Single did not stop"; }
            catch (IllegalStateException expected) { if (!expected.getMessage().equals("the sequence has more than one item")) return "Single multiple"; }
            try { query.SingleDivided(new int[]{0}); return "Single fault skipped"; }
            catch (ArithmeticException expected) {}
            if (query.SumVisits(new int[]{1, 2, 3}) != 9) return "Sum effects";
            if (query.MinVisits(new int[]{4,1,2}) != 4) return "Min effects";
            if (query.AverageVisits(new int[]{1,2,3}) != 5.0) return "Average effects";
            try { query.AverageDivided(new int[]{1},0); return "average fault skipped"; }
            catch (ArithmeticException expected) {}

            if (query.TakeVisits(new int[]{1, 2, 0, 3}) != 203 || query.SkipVisits(new int[]{1, 2, 0, 3}) != 203) return "window effects";
            if (query.CountWindow(new int[]{1, 2, 3}, new int[]{2}) != 2) return "window count";
            try { query.CountWindow(new int[]{}, new int[]{}); return "window count failure skipped"; }
            catch (IndexOutOfBoundsException expected) {}
            if(query.TailVisits(new int[]{1,-2,3,4,0}) != 205) return "tail effects";
            if(query.TailCount(new int[]{1,2,3},new int[]{2}) != 2)return "tail count";
            try {query.TailCount(new int[]{},new int[]{});return "tail count failure skipped";}
            catch(IndexOutOfBoundsException expected){}
            try { query.CountDivided(new int[]{1}, 0); }
            catch (ArithmeticException expected) { return "PASS"; }
            return "projection failure was skipped";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_terminals_preserve_checked_sums_and_first_on_jvm() {
    let Some(result) = support::run(
        &[(
            "PrimitiveTerminals.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveTerminals.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/terminals_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_windows_match_jvm_and_reference() {
    let Some(result) = support::run(
        &[(
            "PrimitiveWindows.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveWindows.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/windows_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_tails_match_jvm_and_reference() {
    let Some(result) = support::run(
        &[(
            "PrimitiveTails.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveTails.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/tails_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_extrema_and_average_match_generic_jvm_contract() {
    let Some(result) = support::run(
        &[(
            "PrimitiveExtrema.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveExtrema.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/extrema_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_single_matches_cardinality_and_fused_pipeline() {
    let Some(result) = support::run(
        &[(
            "PrimitiveSingle.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveSingle.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/single_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn element_at_rejects_negative_indices_before_enumerating() {
    let source = r#"
using System.Linq;
public sealed class IndexQueries {
    public readonly i32 At(in i32[] values, i32 index) => values.ElementAt(index);
    public readonly i32? Default(in i32[] values, i32 index) => values.ElementAtOrDefault(index);
    public readonly i32 Lazy(in i32[] values, i32 index) =>
        values.Where(x => 10 / x > 0).ElementAt(index);
    public readonly i32? LazyDefault(in i32[] values, i32 index) =>
        values.Where(x => 10 / x > 0).ElementAtOrDefault(index);
    public readonly i32 Visits(in i32[] values, i32 index) {
        let mut visits = 0;
        let item = values.Where(x => {
            visits += 1;
            return x > 0;
        }).ElementAt(index);
        return item * 100 + visits;
    }
}
"#;
    let Some(result) = support::run(
        &[("IndexQueries.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.IndexQueriesScript.IndexQueries();
            for (int index : new int[]{Integer.MIN_VALUE,-1,3,Integer.MAX_VALUE}) {
                try { q.At(new int[]{3,4,5}, index); return "invalid index accepted"; }
                catch (IllegalStateException ex) { if (!ex.getMessage().equals("the sequence has no items")) return "inconsistent error"; }
                if (q.Default(new int[]{3,4,5},index)!=null) return "default invalid";
            }
            try { q.At(new int[]{},0); return "empty accepted"; }
            catch (IllegalStateException expected) {}
            if (q.At(new int[]{3,4,5},0)!=3 || q.At(new int[]{3,4,5},2)!=5 || q.Default(new int[]{3,4,5},1)!=4) return "valid index";
            try { q.Lazy(new int[]{0},-1); return "negative lazy index accepted"; }
            catch (IllegalStateException expected) {}
            if(q.LazyDefault(new int[]{0},-1)!=null)return "negative default";
            try { q.LazyDefault(new int[]{0},0); return "default callback fault skipped"; }
            catch (ArithmeticException expected) {}
            try { q.Lazy(new int[]{0},0); return "callback fault skipped"; }
            catch (ArithmeticException expected) {}
            if(q.Visits(new int[]{-1,2,-3,4,5},1)!=404)return "visited too much";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_element_at_uses_checked_windows_and_fused_queries() {
    let Some(result) = support::run(
        &[(
            "PrimitiveElementAt.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveElementAt.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.PrimitiveElementAtScript.PrimitiveElementAt();
            for (int n=0;n<20;n++) for (int seed=0;seed<7;seed++) {
                int[] values=new int[n];for(int i=0;i<n;i++)values[i]=(i*3+seed)%7-3;
                for(int index:new int[]{Integer.MIN_VALUE,-1,0,1,2,7,30,Integer.MAX_VALUE}) {
                    try {
                        int actual=q.Direct(values,index);
                        if(index<0||index>=values.length||actual!=values[index])return "direct wrong";
                    }catch(IllegalStateException e){if(index>=0&&index<values.length||!e.getMessage().equals("the sequence has no items"))return "direct error";}
                    for(int take:new int[]{-1,0,1,2,7,30,Integer.MAX_VALUE}){
                        var expected=new java.util.ArrayList<Integer>();
                        for(int i=values.length-1;i>=Math.max(0,values.length-Math.max(0,take));i--)if(values[i]>0)expected.add(values[i]*3);
                        try {
                            int actual=q.Fused(values,take,index);
                            if(index<0||index>=expected.size()||actual!=expected.get(index))return "fused wrong";
                        }catch(IllegalStateException e){if(index>=0&&index<expected.size()||!e.getMessage().equals("the sequence has no items"))return "fused error";}
                    }
                }
            }
            if(q.LongWindow(new long[]{Long.MIN_VALUE,7,9},1,1)!=Long.MIN_VALUE)return "long";
            if(q.BoolWindow(new boolean[]{true,false},2,1))return "bool";
            if(Float.floatToRawIntBits(q.FloatWindow(new float[]{1,-0.0f},0))!=0x80000000)return "float";
            if(Double.doubleToRawLongBits(q.DoubleValue(new double[]{Double.longBitsToDouble(0x7ff0000000001234L)},0))!=0x7ff0000000001234L)return "double";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_default_index_preserves_null_and_all_windows() {
    let Some(result) = support::run(
        &[(
            "PrimitiveDefaultIndex.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultIndex.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.PrimitiveDefaultIndexScript.PrimitiveDefaultIndex();
            for(int n=0;n<20;n++)for(int seed=0;seed<7;seed++){
                int[] values=new int[n];for(int i=0;i<n;i++)values[i]=(i*3+seed)%7-3;
                for(int index:new int[]{Integer.MIN_VALUE,-1,0,1,2,7,30,Integer.MAX_VALUE}){
                    boolean missing=index<0||index>=n;
                    if(q.Direct(values,index,123)!=(missing?123:values[index])||q.Missing(values,index)!=missing)return "direct";
                    for(int take:new int[]{-1,0,1,2,7,30,Integer.MAX_VALUE}){
                        var expected=new java.util.ArrayList<Integer>();
                        for(int i=values.length-1;i>=Math.max(0,values.length-Math.max(0,take));i--)if(values[i]>0)expected.add(values[i]*3);
                        if(q.Fused(values,take,index)!=(index<0||index>=expected.size()?-42:expected.get(index)))return "fused";
                    }
                }
            }
            if(q.LazyFallback(new int[]{7},0,0)!=7 || q.LazyFallback(new int[]{},0,2)!=5)return "fallback";
            try{q.LazyFallback(new int[]{},0,0);return "fallback fault skipped";}catch(ArithmeticException expected){}
            try{q.Direct(null,-1,123);return "null direct source accepted";}catch(NullPointerException expected){}
            try{q.Fused(null,4,-1);return "null fused source accepted";}catch(NullPointerException expected){}
            if(!q.Present(new boolean[]{false},0)||q.Present(new boolean[]{true},-1)||q.BoolValue(new boolean[]{true,false},0)||!q.BoolValue(new boolean[]{},0))return "bool";
            if(q.LongWindow(new long[]{Long.MIN_VALUE,7},-1,0,-1L)!=Long.MIN_VALUE||q.LongWindow(new long[]{7},1,0,-1L)!=-1)return "long";
            if(Float.floatToRawIntBits(q.FloatWindow(new float[]{1,-0.0f},0))!=0x80000000)return "signed zero";
            if(Float.floatToRawIntBits(q.FloatWindow(new float[]{Float.intBitsToFloat(0x7fc01234)},0))!=0x7fc01234)return "float nan";
            if(Double.doubleToRawLongBits(q.DoubleValue(new double[]{Double.longBitsToDouble(0x7ff8000000001234L)},0))!=0x7ff8000000001234L)return "double nan";
            if(q.DoubleValue(new double[]{},42)!=99.0)return "empty";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
#[ignore = "local JVM timing; compare checked default index with ordinary generic LINQ"]
fn local_jvm_default_index_cost() {
    let Some(result) = support::run(
        &[(
            "PrimitiveDefaultIndex.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultIndex.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.PrimitiveDefaultIndexScript.PrimitiveDefaultIndex();
            var out = new StringBuilder();
            for(int n:new int[]{16,1024,16384}){
                int[] values=new int[n];for(int i=0;i<n;i++)values[i]=i*3-2;
                int[] requested=new int[4096];for(int i=0;i<requested.length;i++)requested[i]=Math.floorMod(i*7919,n+2)-1;
                java.util.function.IntBinaryOperator generic=(i,f)->{Integer v=dev.yog.script.linq.Enumerable.ElementAtOrDefault(dev.yog.script.host.Array.AsList(values),i);return v==null?f:v;};
                java.util.function.IntBinaryOperator direct=(i,f)->q.Direct(values,i,f);
                long checksum=0;for(int warm=0;warm<3;warm++)for(int i:requested){checksum+=generic.applyAsInt(i,-42);checksum-=direct.applyAsInt(i,-42);}
                if(checksum!=0)return "invalid";
                double[][] times={new double[7],new double[7]};
                for(int run=0;run<7;run++)for(int turn=0;turn<2;turn++){
                    int path=(turn+run)%2;var f=path==0?generic:direct;
                    long sum=0,start=System.nanoTime();
                    for(int i:requested)sum+=f.applyAsInt(i,-42);
                    times[path][run]=(System.nanoTime()-start)/(double)requested.length;
                    checksum+=path==0?sum:-sum;
                }
                if(checksum!=0)return "checksum mismatch";
                java.util.Arrays.sort(times[0]);java.util.Arrays.sort(times[1]);
                out.append(n).append(": ").append(times[0][3]).append(" -> ").append(times[1][3]).append(" ns; ");
            }
            return out.toString();
        }).get()"#,
    ) else {
        return;
    };
    assert!(
        !result.contains("invalid") && !result.contains("mismatch"),
        "{result}"
    );
    eprintln!("{result}");
}

#[test]
fn same_authored_default_terminals_match_real_jvm() {
    let Some(result) = support::run(
        &[(
            "PrimitiveDefaultTerminal.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultTerminal.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/default_terminal_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
#[ignore = "local JVM timing; checked nullable last versus bundled generic traversal"]
fn local_jvm_last_or_default_cost() {
    let Some(result) = support::run(
        &[(
            "PrimitiveDefaultTerminal.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultTerminal.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.PrimitiveDefaultTerminalScript.PrimitiveDefaultTerminal();
            var out = new StringBuilder();
            for(int n:new int[]{16,1024,16384}){
                int[][] values=new int[16][];
                for(int v=0;v<values.length;v++){
                    values[v]=new int[v==0?0:n];
                    for(int i=0;i<values[v].length;i++)values[v][i]=i*3-v;
                }
                java.util.function.ToIntFunction<int[]> generic=seq->{Integer v=dev.yog.script.linq.Enumerable.LastOrDefault(dev.yog.script.host.Array.AsList(seq));return v==null?-42:v;};
                java.util.function.ToIntFunction<int[]> direct=seq->q.Last(seq,-42);
                long checksum=0;for(int warm=0;warm<3;warm++)for(int i=0;i<4096;i++){var seq=values[i&15];checksum+=generic.applyAsInt(seq);checksum-=direct.applyAsInt(seq);}
                if(checksum!=0)return "invalid";
                double[][] times={new double[7],new double[7]};
                for(int run=0;run<7;run++)for(int turn=0;turn<2;turn++){
                    int path=(turn+run)%2;var f=path==0?generic:direct;
                    long sum=0,start=System.nanoTime();
                    for(int i=0;i<4096;i++)sum+=f.applyAsInt(values[i&15]);
                    times[path][run]=(System.nanoTime()-start)/4096.0;
                    checksum+=path==0?sum:-sum;
                }
                if(checksum!=0)return "checksum mismatch";
                java.util.Arrays.sort(times[0]);java.util.Arrays.sort(times[1]);
                out.append(n).append(": ").append(times[0][3]).append(" -> ").append(times[1][3]).append(" ns; ");
            }
            return out.toString();
        }).get()"#,
    ) else {
        return;
    };
    assert!(
        !result.contains("invalid") && !result.contains("mismatch"),
        "{result}"
    );
    eprintln!("{result}");
}

#[test]
fn nullable_terminals_keep_generic_callback_order_and_faults() {
    let source = r#"
using System.Linq;
public sealed class DefaultCallbackOrder {
    public readonly i32 First(in i32[] values) => values.FirstOrDefault(x => 10 / x > 0) ?? -42;
    public readonly i32 Last(in i32[] values) => values.LastOrDefault(x => 10 / x > 0) ?? -42;
    public readonly i32 Single(in i32[] values) => values.SingleOrDefault(x => 10 / x > 0) ?? -42;
    public readonly i32 Visits(in i32[] values) {
        let mut visits = 0;
        let item = values.Where(x => {
            visits += 1;
            return x > 0;
        }).FirstOrDefault() ?? -1;
        return item * 100 + visits;
    }
}
"#;
    let Some(result) = support::run(
        &[("DefaultCallbackOrder.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var q=new t.DefaultCallbackOrderScript.DefaultCallbackOrder();
            if(q.First(new int[]{1,0})!=1||q.First(new int[]{})!=-42)return "first short circuit";
            if(q.Visits(new int[]{-1,2,3})!=202||q.Visits(new int[]{-1,0})!=-98)return "visits";
            try{q.Last(new int[]{1,0});return "last fault lost";}catch(ArithmeticException expected){}
            try{q.Single(new int[]{1,0});return "single fault lost";}catch(ArithmeticException expected){}
            try{q.Single(new int[]{1,2,0});return "single many lost";}catch(IllegalStateException expected){
                if(!"the sequence has more than one item".equals(expected.getMessage()))return "single many message";
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_authored_contains_matches_real_jvm() {
    let Some(result) = support::run(
        &[(
            "PrimitiveContains.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveContains.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/contains_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn contains_fallback_keeps_effects_and_needle_before_enumeration() {
    let source = r#"
using System.Linq;
public sealed class ContainsEffects {
    public readonly bool Fault(in i32[] values, i32 needle) =>
        values.Where(x => 10 / x > 0).Contains(needle);
    public readonly i32 Visits(in i32[] values, i32 needle) {
        let mut visits = 0;
        let found = values.Where(x => {
            visits += 1;
            return x > 0;
        }).Contains(needle);
        return visits * 10 + (found ? 1 : 0);
    }
    public readonly bool Needle(in i32[] values, i32 divisor) =>
        values.Where(x => 10 / x > 0).Contains(10 / divisor);
}
"#;
    let Some(result) = support::run(
        &[("ContainsEffects.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var q = new t.ContainsEffectsScript.ContainsEffects();
            if(!q.Fault(new int[]{1,0},1))return "early stop";
            if(q.Visits(new int[]{-1,2,3},2)!=21||q.Visits(new int[]{-1,2,3},4)!=30)return "visits";
            try{q.Fault(new int[]{1,0},2);return "callback fault lost";}catch(ArithmeticException expected){}
            try{q.Needle(new int[]{},0);return "needle fault lost";}catch(ArithmeticException expected){}
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
#[ignore = "local JVM timing; checked primitive membership versus bundled generic traversal"]
fn local_jvm_contains_cost() {
    let Some(result) = support::run(
        &[(
            "PrimitiveContains.ys",
            include_str!("fixtures/native_linq_pipeline/PrimitiveContains.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/contains_bench.java.txt"),
    ) else {
        return;
    };
    assert!(
        !result.contains("invalid") && !result.contains("mismatch"),
        "{result}"
    );
    eprintln!("{result}");
}

#[test]
fn same_byte_windows_match_jvm_and_reference() {
    let Some(result) = support::run(
        &[(
            "ByteWindows.ys",
            include_str!("fixtures/native_linq_pipeline/ByteWindows.ys"),
        )],
        include_str!("fixtures/native_linq_pipeline/byte_windows_jvm_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn byte_membership_preserves_fallible_needle() {
    let source = r#"using System.Linq; public sealed class ByteEffects {
        public static bool Contains(in u8[] values, in u8[] needles) =>
            values.Take(0).Contains(needles[0]);
    }"#;
    let Some(result) = support::run(
        &[("ByteEffects.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            if (t.ByteEffectsScript.ByteEffects.Contains(new int[]{255}, new int[]{255})) return "wrong match";
            try {
                t.ByteEffectsScript.ByteEffects.Contains(new int[0], new int[0]);
                return "needle not evaluated";
            } catch (IndexOutOfBoundsException expected) { return "PASS"; }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
