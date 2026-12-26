import ctypes, os, sys, time, struct, collections
from ctypes import wintypes as w
k=ctypes.WinDLL("kernel32",use_last_error=True)
k.CreateFileW.restype=w.HANDLE; k.GetCompressedFileSizeW.restype=w.DWORD
k.CreateFileW.argtypes=[w.LPCWSTR,w.DWORD,w.DWORD,w.LPVOID,w.DWORD,w.DWORD,w.HANDLE]
k.GetFileInformationByHandleEx.argtypes=[w.HANDLE,ctypes.c_int,w.LPVOID,w.DWORD]; k.CloseHandle.argtypes=[w.HANDLE]
def entries(d):
    h=k.CreateFileW(d,1,7,None,3,0x02000000,None)
    if h in(None,w.HANDLE(-1).value): return
    buf=ctypes.create_string_buffer(1<<16)
    try:
        while k.GetFileInformationByHandleEx(h,10,buf,len(buf)):
            raw=buf.raw; o=0
            while True:
                nxt,_=struct.unpack_from("<II",raw,o)
                cr,ac,wr,ch,length,alloc=struct.unpack_from("<6q",raw,o+8)
                attr,nl,ea=struct.unpack_from("<III",raw,o+56)
                num,=struct.unpack_from("<Q",raw,o+96)
                yield raw[o+104:o+104+nl].decode("utf-16le","replace"),length,alloc,attr,ea,wr,ch,num
                if not nxt: break
                o+=nxt
    finally: k.CloseHandle(h)
def size(p):
    hi=w.DWORD(); lo=k.GetCompressedFileSizeW(p,ctypes.byref(hi)); return None if lo==0xffffffff and ctypes.get_last_error() else hi.value<<32|lo
if __name__=="__main__":
    root=sys.argv[1]; c=collections.Counter(); b=collections.Counter(); ex=[]; t=0; n=0
    for d,_,_ in os.walk(root):
        for name,L,A,attr,ea,wr,ch,num in entries(d):
            if attr&0x10 or not L: continue
            p=os.path.join(d,name); t0=time.perf_counter(); s=size(p); t+=time.perf_counter()-t0; n+=1
            if s is None: c["no answer"]+=1; continue
            r=4096*-(-L//4096)
            key=("alloc0" if A==0 else "alloc=round" if A==r else "alloc<len" if A<L else "alloc>", "attr%x"%(attr&~0x27), "ea%x"%ea, "same" if s==L else "less" if s<L else "more")
            c[key]+=1; b[key]+=L-s
            if key[0]!="alloc0" and s<L and len(ex)<6: ex.append((p,L,A,s,hex(attr),ea))
        if n>40000: break
    print(n,"files",round(t/n*1e6,1),"us each"); 
    for kk,v in c.most_common(30): print(v,round(b[kk]/1e6),kk)
    for e in ex: print(e)
