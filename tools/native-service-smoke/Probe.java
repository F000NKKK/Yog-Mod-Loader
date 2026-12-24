import java.util.Arrays;
import java.util.Random;
import dev.yog.api.YogBus;
import yogscript.yog_vlsi.CallerScript;
public class Probe {
    record Request(int[] depths,double[] subtotals,double printShare,int maxDepth) {}
    static double[] reference(int[] depths, double[] costs, double printShare, int maxDepth) {
        if (depths.length==0 || costs.length/6!=depths.length || costs.length%6!=0) return new double[0];
        double[] total=new double[6];
        for(int row=0; row<depths.length; row++) {
            int depth=depths[row]; if(depth<1 || depth>maxDepth) return new double[0];
            double share=printShare; for(int level=1;level<depth;level++) share*=printShare;
            for(int m=0;m<6;m++) total[m]+=costs[row*6+m]*share;
        }
        for(int m=0;m<6;m++) total[m]=Math.ceil(total[m]); return total;
    }
    public static void main(String[] args) {
        System.load(args[0]); dev.yog.NativeBridge.nativeInit(args[1]);
        Random r=new Random(42);
        for(int i=0;i<1000;i++) {
            int n=i%33; int[] depths=new int[n]; double[] costs=new double[n*6]; double share=(i%7+1)/8.;
            for(int k=0;k<n;k++) depths[k]=1+r.nextInt(8);
            for(int k=0;k<costs.length;k++) costs[k]=r.nextInt(10000)/8.;
            if(i%11==0 && n>0) depths[0]=0;
            if(i%13==0 && costs.length>0) costs=Arrays.copyOf(costs,costs.length-1);
            double[] expected=reference(depths,costs,share,8);
            double[] result=CallerScript.Caller.Run(depths,costs,share,8);
            if(!Arrays.equals(expected,result)) throw new AssertionError(i+": "+Arrays.toString(expected)+" vs "+Arrays.toString(result));
            if(i%100==0) {
                double[] direct=YogBus.call("yog-vlsi:fabrication_quote",new Request(depths,costs,share,8),double[].class);
                if(!Arrays.equals(expected,direct)) throw new AssertionError("direct frame mismatch");
            }
        }
        int address=dev.yog.YogBus.resolve("yog-vlsi:fabrication_quote");
        if(dev.yog.YogBus.call(address,new byte[]{1,2}).ok()) throw new AssertionError("malformed frame accepted");
        double[] finalReply=CallerScript.Caller.Run(new int[]{1},new double[]{1,2,3,4,5,6},1.0,8);
        if(!Arrays.equals(finalReply,new double[]{1,2,3,4,5,6})) throw new AssertionError("provider damaged by malformed frame");
        System.out.println("PASS: 1000 generated JVM-to-native calls, 10 direct bus frame calls, malformed frame rejected and valid call recovered");
    }
}
