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
