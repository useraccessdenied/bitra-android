import re,collections,sys
L=open(sys.argv[1],errors='replace').read().splitlines()
print(len(L),'lines, last',L[-1][:16])
def u(t,pat,n=20,w=220,ex=r' at |type=1400'):
    c=collections.OrderedDict()
    for l in L:
        if re.search(pat,l) and not re.search(ex,l):
            s=re.sub(r'\[\s*(\d+\.\d)\d*\]\[\s*T\s*\d+\] (LC )?',r'\1 ',l)
            k=re.sub(r'0x[0-9a-f]+|\d+','#',s)[:130]; c.setdefault(k,[0,s]); c[k][0]+=1
    print('==',t,len(c)); [print(f'{a}x {b[:w]}') for a,b in list(c.values())[:n]]
u('milestones',r"starting service '(zygote|surfaceflinger|bootanim)'|boot_completed|Boot is finished|System now ready|sys\.boot_completed|Starting phase (500|600|1000)|SystemServerTiming.*StartSystemUI|BootReceiver|bootanim.*exited",20)
u('watchdog/fatal',r"WATCHDOG|FATAL EXCEPTION|Abort message|>>> |Kernel panic|Unable to handle|Blocked in",15,260)
u('java exc',r"E/AndroidRuntime.*(Exception|Error)",10,260)
u('native/kernel',r"(F/|prng|conditioner|Operation not supported|not found!)",12)
u('svc exits',r"init: Service '.*(exited with status [1-9]|received signal)",12)
