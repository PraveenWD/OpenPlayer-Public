package org.openplayer.app;

import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Build;
import android.os.SystemClock;

import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.List;

/** Optional head pose sources. A handset gyro does not measure a listener's head.
 * Only a headset tracker exposed by Android or an on-device OpenTrack sender
 * qualifies. No packets are sent and nothing is persisted. */
final class HeadPose implements SensorEventListener, AutoCloseable {
    private static final long EXPIRY_MS = 400;
    private static final String HEAD_TRACKER = "android.sensor.head_tracker";
    private final SensorManager sensors;
    private volatile boolean closed;
    private volatile DatagramSocket socket;
    private volatile boolean portUnavailable;
    private volatile float sensorYaw, localYaw;
    private volatile long sensorWhen, localWhen;
    private Sensor sensor;
    private double centre = Double.NaN;

    HeadPose(Context context) {
        sensors=context.getSystemService(SensorManager.class);
        if (sensors!=null && Build.VERSION.SDK_INT>=33) {
            try {
                attach(sensors.getSensorList(Sensor.TYPE_ALL));
                sensors.registerDynamicSensorCallback(changes);
                attach(sensors.getDynamicSensorList(Sensor.TYPE_ALL));
            } catch (RuntimeException unavailable) {
                // Some vendors restrict headset sensors to their own audio service.
            }
        }
        Thread input=new Thread(this::listen,"headphone-pose");
        input.setDaemon(true);
        input.start();
    }

    private final SensorManager.DynamicSensorCallback changes = new SensorManager.DynamicSensorCallback() {
        @Override public void onDynamicSensorConnected(Sensor s) { attach(s); }
        @Override public void onDynamicSensorDisconnected(Sensor s) {
            if (sensor==s) {
                sensors.unregisterListener(HeadPose.this,s);
                sensor=null;
                sensorWhen=0;
                centre=Double.NaN;
            }
        }
    };
    private void attach(List<Sensor> list) {for (Sensor s:list) attach(s);}
    private void attach(Sensor item) {
        if (closed || sensor!=null || !HEAD_TRACKER.equals(item.getStringType())) return;
        try {
            if (sensors.registerListener(this,item,25_000)) sensor=item;
        } catch (RuntimeException unavailable) { /* Use the local receiver. */ }
    }

    // The headset sensor reports an axis-angle vector in radians. Its forward
    // direction is +Y, with +X to the right and +Z up.
    static double heading(float x,float y,float z) {
        double norm=Math.sqrt(x*x+y*y+z*z);
        if (!Double.isFinite(norm))return Double.NaN;
        if (norm<1e-8)return 0;
        double k=Math.sin(norm/2)/norm,w=Math.cos(norm/2);
        double qx=x*k,qy=y*k,qz=z*k;
        return Math.toDegrees(Math.atan2(2*(qx*qy-w*qz),1-2*(qx*qx+qz*qz)));
    }
    @Override public void onSensorChanged(SensorEvent event) {
        if (closed || event.sensor!=sensor || event.values.length<3) return;
        double current=heading(event.values[0],event.values[1],event.values[2]);
        if (!Double.isFinite(current)) return;
        if (!Double.isFinite(centre) || (Build.VERSION.SDK_INT>=33 && event.firstEventAfterDiscontinuity))centre=current;
        sensorYaw=(float)Math.IEEEremainder(current-centre,360);
        sensorWhen=SystemClock.elapsedRealtime();
    }
    @Override public void onAccuracyChanged(Sensor s,int accuracy) {}

    static float decode(ByteBuffer bytes,int length) {
        if (length!=48 || bytes.limit()<48)return Float.NaN;
        double yaw=bytes.order(ByteOrder.LITTLE_ENDIAN).getDouble(24);
        return yaw>=-180 && yaw<=180 ? (float)yaw : Float.NaN;
    }

    private void listen() {
        try (DatagramSocket receiver=new DatagramSocket(null)) {
            socket=receiver;
            if (closed)return;
            receiver.bind(new InetSocketAddress(InetAddress.getByAddress(new byte[]{127,0,0,1}),4242));
            byte[] block=new byte[49];
            ByteBuffer data=ByteBuffer.wrap(block);
            DatagramPacket packet=new DatagramPacket(block,block.length);
            while (!closed) {
                packet.setLength(block.length);
                receiver.receive(packet);
                if (!packet.getAddress().isLoopbackAddress())continue;
                float yaw=decode(data,packet.getLength());
                if (Float.isFinite(yaw)) {
                    localYaw=yaw;
                    localWhen=SystemClock.elapsedRealtime();
                }
            }
        } catch (IOException | SecurityException unavailable) {
            if (!closed)portUnavailable=true;
        }
    }
    private static boolean fresh(long stamp,long now) {
        return stamp!=0 && now-stamp<=EXPIRY_MS;
    }
    float yaw() {
        long now=SystemClock.elapsedRealtime();
        if (fresh(sensorWhen,now)) return sensorYaw;
        return fresh(localWhen,now) ? localYaw : 0;
    }
    String description() {
        long now=SystemClock.elapsedRealtime();
        if (fresh(sensorWhen,now))return "Head tracking · headset";
        if (fresh(localWhen,now))return "Head tracking · OpenTrack";
        return portUnavailable?"Fixed · tracker port unavailable":"Fixed · waiting for a tracker";
    }
    @Override public void close() {
        closed=true;
        DatagramSocket receiver=socket;
        if (receiver!=null)receiver.close();
        if (sensors!=null && Build.VERSION.SDK_INT>=33) {
            sensors.unregisterListener(this);
            sensors.unregisterDynamicSensorCallback(changes);
        }
    }
}
