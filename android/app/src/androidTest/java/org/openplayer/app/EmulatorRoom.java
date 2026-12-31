package org.openplayer.app;

import android.content.Context;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Build;
import java.io.Closeable;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

/**
 * Emulator-only fixture. The host's loopback mDNS traffic cannot cross the
 * emulator's NAT. Register its presence locally and pass encrypted bytes
 * unchanged to the test server through the emulator gateway. The real app
 * must still discover the service, authenticate and play the selected file.
 */
final class EmulatorRoom implements Closeable,NsdManager.RegistrationListener {
    static final String ID="B47F3E";
    private final NsdManager directory;
    private final ServerSocket listener;
    private final Set<Socket> sockets=ConcurrentHashMap.newKeySet();
    private final ExecutorService io=Executors.newFixedThreadPool(8);
    private final CountDownLatch ready=new CountDownLatch(1);
    private final int remotePort;
    private final String serviceName,serviceType,version;
    private volatile boolean registered;

    EmulatorRoom(Context context,int port) throws IOException {
        this(context,port,null);
    }
    EmulatorRoom(Context context,int port,String serverRoom) throws IOException {
        if(!"ranchu".equals(Build.HARDWARE)&&!"goldfish".equals(Build.HARDWARE))
            throw new IOException("This fixture requires the standard Android emulator");
        if(port<1024||port>65535)throw new IOException("Missing test endpoint");
        if(serverRoom!=null&&!serverRoom.matches("[A-F0-9]{6}"))throw new IOException("Invalid server ID");
        // A server checks its authenticated catalog ID against its mDNS alias.
        serviceName=serverRoom==null?"OpenPlayer-"+ID:"OpenServer-"+serverRoom;
        serviceType=serverRoom==null?"_openplayer._tcp.":"_op-library._tcp.";
        version="2";
        remotePort=port;
        directory=(NsdManager)context.getSystemService(Context.NSD_SERVICE);
        listener=new ServerSocket(0,4);
        listener.setSoTimeout(60000);
    }
    void start() throws Exception {
        NsdServiceInfo alias=new NsdServiceInfo();
        alias.setServiceName(serviceName);
        alias.setServiceType(serviceType);
        alias.setPort(listener.getLocalPort());
        alias.setAttribute("v",version);
        directory.registerService(alias,NsdManager.PROTOCOL_DNS_SD,this);
        if(!ready.await(8,TimeUnit.SECONDS)||!registered)throw new IOException("Emulator discovery failed");
        io.execute(()->{
            try{
                // Pairing, clock, video, and a small allowance for reconnects.
                for(int i=0;i<6&&!listener.isClosed();i++){
                    Socket local=listener.accept();
                    sockets.add(local);
                    InetAddress address=local.getInetAddress();
                    if(!(address.isLoopbackAddress()||java.net.NetworkInterface.getByInetAddress(address)!=null)){
                        local.close();continue;
                    }
                    Socket host=new Socket();
                    sockets.add(host);
                    host.connect(new InetSocketAddress("10.0.2.2",remotePort),4000);
                    local.setTcpNoDelay(true);host.setTcpNoDelay(true);
                    io.execute(()->copy(local,host));
                    io.execute(()->copy(host,local));
                }
            }catch(IOException|java.util.concurrent.RejectedExecutionException finished){/* test ended */}
        });
    }
    private static void copy(Socket source,Socket target){
        try{
            byte[] buffer=new byte[32768];
            java.io.InputStream in=source.getInputStream();
            java.io.OutputStream out=target.getOutputStream();
            int n;
            while((n=in.read(buffer))>0)out.write(buffer,0,n);
            target.shutdownOutput();
        }catch(IOException closed){/* test ended */}
    }
    @Override public void onServiceRegistered(NsdServiceInfo service){
        registered=serviceName.equals(service.getServiceName());ready.countDown();
    }
    @Override public void onRegistrationFailed(NsdServiceInfo info,int code){ready.countDown();}
    @Override public void onServiceUnregistered(NsdServiceInfo info){}
    @Override public void onUnregistrationFailed(NsdServiceInfo info,int code){}
    @Override public void close() throws IOException {
        try{directory.unregisterService(this);}catch(IllegalArgumentException ignored){}
        listener.close();
        for(Socket socket:sockets)socket.close();
        io.shutdownNow();
    }
}
