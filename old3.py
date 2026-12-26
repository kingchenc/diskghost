import os, sys, time, collections, subprocess, json, statistics as st, winreg
from concurrent.futures import ThreadPoolExecutor
from old1 import *
exe=sys.argv[1]
print(subprocess.run(["compact","/compactos:query"],capture_output=True,text=True).stdout.strip())
try:
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,r"SYSTEM\Setup") as h: print("Setup\\Compact =",winreg.QueryValueEx(h,"Compact"))
except OSError as e: print("Setup\\Compact:",e)
def scan(d,ask):
    env={**os.environ,"DISKGHOST_DATA":os.path.abspath("nodata")}; 
    if ask: env["ASK_ALL"]="1"
    b=time.perf_counter(); o=subprocess.run([exe,"scan",d,"--no-mft","--json"],capture_output=True,env=env); t=time.perf_counter()-b
    j=json.loads(o.stdout); return t,j["total_size"],j["total_files"]
def listed(root):
    out=[]
    for d,_,_ in os.walk(root):
        for name,L,A,attr,ea,wr,ch,num in entries(d) or ():
            if attr&0x410 or not L: continue
            out.append((os.path.join(d,name),L,A,num,ch))
    return out
S=r"C:\Windows\System32"
first=listed("C:\\")                      # nothing is opened here
print("listed on C:",len(first),"names",sum(1 for f in first if f[2]==0),"with nothing set aside")
by=collections.defaultdict(list)
for f in first: by[f[3]].append(f)
right={n for n,a in by.items() if any(f[2]==0 for f in a)}
print("files",len(by),"some name says packed",len(right),"of them a name says otherwise",sum(1 for n in right if any(f[2] for f in by[n])))
print("scan System32",scan(S,False)); print("scan C:\\",scan("C:\\",False)); print("scan C:\\ again",scan("C:\\",False)); print("by the table",json.loads(subprocess.run([exe,"scan","C:\\","--mft","--json"],capture_output=True).stdout)["total_size"])
b=time.perf_counter()
with ThreadPoolExecutor(8) as p: truth=dict(zip(by,p.map(lambda n:size(by[n][0][0]),by)))
print("asked for all, 8 threads",round(time.perf_counter()-b,1),"s")
packed={n for n,s in truth.items() if s is not None and s<by[n][0][1] and by[n][0][2]>=by[n][0][1] or n in right}
lost=packed-right
print("packed files",len(packed),"no name says it",len(lost),"MB counted too much where no name says it",round(sum(by[n][0][1]-(truth[n] or 0) for n in lost)/1e6))
where=collections.Counter("\\".join(by[n][0][0].split("\\")[:3]) for n in packed); print(where.most_common(8))
for name in (S,r"C:\Windows",r"C:\\"):
    t={0:[],1:[]}; got={}
    for i in range(5):
        for a in (0,1): r=scan(name,a); t[a].append(r[0]); got[a]=r[1:]
    print(name,"as it is",[round(x,2) for x in t[0]],got[0],"asking for each",[round(x,2) for x in t[1]],got[1])
