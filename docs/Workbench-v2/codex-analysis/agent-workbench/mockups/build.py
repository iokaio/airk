# SPDX-License-Identifier: Apache-2.0
"""Render paired screen-local agent concepts and their offline comparison gallery."""

import argparse
import json
from pathlib import Path
import sys

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
DEST = HERE.parent
ORIGINAL = DEST.parent / "mockups"
sys.path.insert(0, str(ORIGINAL))
import drawing as ui
import render as original

W, H = 1680, 1030
NAV = "#18273A"
TEXT = "#202B3D"
SOFT = "#516073"
MIST = "#F2F4F8"
EDGE = "#D8DEE8"
VIOLET = "#5143B1"
LILAC = "#EFEDFF"
WHITE = "#FFFFFF"
GREEN = "#076B56"

NAV_GROUPS = (
    ("WORKSPACE", ("Guide", "Search", "Evidence", "Briefs", "Conflicts")),
    ("SUPERVISION", ("Activity", "Reports", "Assignments", "MCP")),
    ("SETTINGS", ("Conversation", "Records", "Hosts")),
)
LABELS = {"Guide":"Workflow guide","Search":"Search","Evidence":"Evidence desk",
          "Briefs":"Briefs","Conflicts":"Conflicts","Activity":"Run activity",
          "Reports":"Change reports","Assignments":"Assignments","MCP":"Query records",
          "Conversation":"Conversation","Records":"Local records","Hosts":"Workspaces"}
HOSTS = {41:"VS Code",42:"Orca ADE"}
IMPORTER = {3,9,10,13,20,27,28}
HOOKS = {
    "Guide":"Stage selection or test receipt",
    "Search":"Selected result and live span",
    "Evidence":"Selection or source-revision change",
    "Briefs":"Brief version and delivery receipt",
    "Conflicts":"Evidence or decision revision",
    "Activity":"Tool completion when observable",
    "Reports":"Decision or review annotation",
    "Assignments":"Worktree and revision selection",
    "MCP":"Scoped read and continuation",
    "Conversation":"Session and tool lifecycle",
    "Records":"Retention preview event",
    "Hosts":"Host selection and revision",
}


# Each direct turn illustrates a human instruction and a distinct observable result.
DIRECT = {
    5: ("Implement the v2 writer and run the v1 fixture on the changed tree.",
        "CLI file edit in Exporter, followed by a foreground fixture run.",
        "I added a separate v2 writer. The v1 fixture passed on this working tree. The installed importer still needs its own check.",
        "E4 · writer diff     T7 · selected fixture"),
    34: ("Narrow the guide’s claim to Manuscript DOCX. Leave Archive open.",
         "CLI applied a one-line Markdown edit. Review note C17 was retained.",
         "I changed the sentence in the compatibility guide. The Archive claim is still open because QA-17 only exercised Manuscript DOCX.",
         "E17 · docs/compatibility.md     D17 · decision"),
    35: ("Trace the writer change and draft the two remedies for Maya.",
         "MCP read the contract revision and writer diff. Decision draft created.",
         "The later implementation includes Cut scenes. I found no recorded approval for that change. Maya can restore omission or approve a contract change.",
         "Contract §4 · 12 Nov     DOCX writer @ b83e219"),
    36: ("Run the two-scene export on b83e219 and inspect the resulting DOCX.",
         "Foreground export completed. Both unique text sentinels were found.",
         "BLUE HARBOR and AMBER LANTERN both appear. For this build and fixture, Manuscript DOCX includes the Cut scene. Archive was outside this test.",
         "QA-17 · retained export and run identity"),
    40: ("Show me exactly what the agent changed and whether it was tested.",
         "MCP linked the working diff to E17. No release test receipt was found.",
         "The surviving edit narrows the statement to Manuscript DOCX. The document edit is attributable. A passing release test is still unverified.",
         "E17 · docs diff     QA follow-up open")
}

def states_for(s):
    return ("quiet", "options", "direct") if int(s["id"][:2]) in DIRECT else ("quiet", "options")

def load_screens():
    profiles = json.loads((HERE/"screen-profiles.json").read_text(encoding="utf-8"))
    source = {s["id"]:s for s in original.screens()}
    if {p["id"] for p in profiles} != set(source):
        raise ValueError("Baseline and alternative screen IDs differ")
    items = [dict(source[p["id"]], **{k:v for k,v in p.items() if k!="id"}, comparable=True)
             for p in profiles]
    for s in json.loads((HERE/"new-screens.json").read_text(encoding="utf-8")):
        items.append(dict(s,comparable=False))
    if len({s["id"] for s in items}) != len(items):
        raise ValueError("Duplicate alternative ID")
    return items

def profile(s):
    number = int(s["id"][:2])
    host = HOSTS.get(number,"Localhost browser")
    if number>32:
        root = "QA/exports" if number==36 else "Manuscript"
        agent = "Codex" if number in (35,36,44) else "Claude Code"
        work = "Manuscript exports"
    else:
        root = "Importer" if number in IMPORTER else "Exporter"
        agent = "Codex" if number in {5,6,8,9,13,17,18,20,27,31,32} else "Claude Code"
        work = "Payout CSV"
    return host,root,agent,work

class Frame(ui.Canvas):
    def __init__(self):
        self.image=Image.new("RGB",(W,H),MIST)
        self.draw=ImageDraw.Draw(self.image)

    def button(self,x,y,label,style="line",size=15):
        width=int(self.measure(label,size,ui.BOLD))+28
        fills={"solid":(VIOLET,WHITE),"line":(WHITE,VIOLET),"tint":(LILAC,VIOLET)}
        fill,ink=fills[style]
        self.box(x,y,width,34,fill,6,EDGE if style=="line" else None)
        self.text(x+14,y+9,label,size,ink,ui.BOLD)
        return width

    def tag(self,x,y,label):
        width=int(self.measure(label,13,ui.BOLD))+18
        self.box(x,y,width,25,"#E7EAEE",5)
        self.text(x+9,y+6,label,13,SOFT,ui.BOLD)
        return width

    def border(self,x,y,w,h,fill=WHITE):
        self.box(x,y,w,h,fill,10,EDGE)

    def brand(self,x,y):
        for dx,dy in ((0,7),(7,0),(14,7)):
            self.box(x+dx,y+dy,10,11,"#ACB4FF",2)

    def hosts(self,s):
        host,root,_,work=profile(s)
        if host=="Localhost browser":
            self.box(0,0,W,43,"#E5E8EF")
            for i,colour in enumerate(("#9FA8BA","#AEB7C5","#C2C8D2")):
                self.dot(20+i*17,21,5,colour)
            self.box(88,7,183,35,WHITE,7)
            self.text(104,17,"AIRK Workbench",14,TEXT,ui.BOLD)
            self.box(295,7,780,29,"#F2F4F8",8)
            self.text(314,14,"127.0.0.1  /  workbench",14,SOFT,ui.MONO)
            self.text(1433,14,"Local service workspace",14,SOFT)
        elif host=="VS Code":
            self.box(0,0,W,43,"#243446")
            self.text(18,12,"VS Code",17,"#D8EAFF",ui.BOLD)
            self.text(124,14,"File     Edit     Selection     View     Go     Run     Terminal",14,WHITE)
            self.text(882,14,"Manuscript  /  docs/compatibility.md  /  AIRK Workbench",14,WHITE)
        else:
            self.box(0,0,W,43,"#242138")
            self.text(18,12,"Orca ADE",17,"#E5DDFF",ui.BOLD)
            self.text(133,14,"Manuscript   /   docs-v2",14,WHITE)
            self.text(456,14,"Terminal     Files     Diff     • AIRK Workbench",14,WHITE)
            self.text(1392,14,"Worktree  /  docs-v2",14,"#DADEF0")
        self.box(0,43,177,H-43,NAV)
        self.brand(18,68)
        self.text(55,69,"AIRK",24,WHITE,ui.BOLD)
        y=128
        for group,keys in NAV_GROUPS:
            self.text(18,y,group,12,"#A4B5CB",ui.BOLD)
            y+=26
            for key in keys:
                selected=s["area"]==key
                if selected:
                    self.box(9,y-5,159,34,"#364260",6)
                    self.box(9,y+1,3,22,"#B9B1FF",1)
                self.icon(key,18,y+4,"#CCD1E0")
                self.text(46,y+4,LABELS[key],15,WHITE if selected else "#CBD4DF",
                          ui.BOLD if selected else ui.REG)
                y+=37
            y+=19
        self.line(16,897,160,897,"#39485C")
        self.text(18,915,"ACTIVE PROJECT",12,"#A4B5CB",ui.BOLD)
        self.paragraph(18,941,150,work,16,WHITE,ui.BOLD,23)
        self.text(18,995,"LOCAL  /  JR",12,"#A4B5CB",ui.MONO)

        self.text(203,69,"Workspace",15,SOFT)
        self.text(284,69,"/",15,"#93A3B5")
        self.text(305,69,work,15,VIOLET,ui.BOLD)
        self.text(202,105,s["title"],37,TEXT,ui.BOLD)
        self.paragraph(204,161,1190,s["subtitle"],17,SOFT)
        self.button(1458,100,"Switch workspace")
        self.line(199,198,1655,198,EDGE)

def baseline_canvas(s):
    # Reuse the original feature pane at its native resolution so like-for-like
    # comparison isolates the new agent interaction. Its inspector moves below.
    return original.render(s).crop((234,264,1013,857))

def new_canvas(c,s,host):
    x,y,w,h=201,220,779,593
    c.border(x,y,w,h)
    c.text(x+23,y+24,s["panel"],24,TEXT,ui.BOLD)
    c.line(x+23,y+69,x+w-23,y+69,EDGE)
    rows=s["body"]
    kind=s["kind"]
    if kind in ("conflicts","host"):
        rows=rows or [
            ["Documentation","Omit Cut scenes","Approved contract §4 · 12 Nov","Policy"],
            ["Implementation","Include every scene","DOCX writer @ b83e219 · 18 Nov","Observed"],
            ["QA reproduction","Both sentinels appear","QA-17 · release candidate · 20 Nov","Reproduced"]]
        y0=y+87
        for i,(label,title,evidence,tag) in enumerate(rows):
            top=y0+i*108
            c.box(x+24,top,w-48,96,("#F3F0FF","#EFF5FA","#F0F6F2")[i],7)
            c.text(x+40,top+13,label.upper(),12,SOFT,ui.BOLD)
            c.text(x+40,top+34,title,20,TEXT,ui.BOLD)
            c.text(x+40,top+65,evidence,16,SOFT)
            c.pill(x+590,top+33,tag)
        c.text(x+24,y+434,"Awaiting owner decision",20,TEXT,ui.BOLD)
        c.paragraph(x+24,y+468,w-52,"The approved rule, observed implementation, and reproduced behavior have different evidentiary roles.",17,SOFT)
        buttons={"VS Code":"Open editor selection","Orca ADE":"Open worktree diff","Localhost browser":"Open retained citation"}
        c.button(x+24,y+527,buttons[host])
    elif kind in ("redline","patch"):
        cursor=y+92
        for title,body in rows:
            remove=title in ("Current guide","Deleted line")
            positive=title in ("Proposed wording","Added line")
            bg="#FCEFE9" if remove else "#EAF5EF" if positive else "#F4F5F9"
            c.box(x+24,cursor,w-48,92,bg,7)
            c.text(x+42,cursor+11,title.upper(),13,SOFT,ui.BOLD)
            c.paragraph(x+42,cursor+36,w-90,body,18,TEXT,step=25)
            cursor+=103
        c.button(x+24,y+525,"Inspect cited revision")
    elif kind=="decision":
        for i,(title,body,cost) in enumerate(rows):
            top=y+100+i*155
            c.border(x+24,top,w-48,133,"#F6F5FB" if i==0 else "#F4F7F6")
            c.text(x+42,top+17,title,23,TEXT,ui.BOLD)
            c.paragraph(x+42,top+56,w-90,body,17,SOFT)
            c.text(x+42,top+94,cost,16,VIOLET,ui.BOLD)
        c.text(x+24,y+434,"Decision owner   Maya, manuscript product owner",17,TEXT,ui.BOLD)
        c.button(x+24,y+500,"Prepare decision record")
    elif kind=="qa":
        c.text(x+24,y+93,"Build b83e219    /    Fixture: two scenes    /    QA-17",17,SOFT)
        for i,(label,value,result,tag) in enumerate(rows):
            top=y+145+i*89
            c.text(x+25,top,label,18,TEXT,ui.BOLD)
            c.text(x+217,top,value,17,VIOLET,ui.MONO)
            c.text(x+217,top+28,result,16,SOFT)
            c.pill(x+619,top,tag)
            c.line(x+24,top+63,x+w-24,top+63,EDGE)
        c.button(x+24,y+506,"Inspect exported DOCX")
    elif kind=="picker":
        for i,(name,cap,state) in enumerate(rows):
            top=y+96+i*85
            c.border(x+24,top,w-48,72,LILAC if i==0 else WHITE)
            c.text(x+43,top+12,name,19,TEXT,ui.BOLD)
            c.text(x+43,top+42,cap,16,SOFT)
            c.pill(x+610,top+21,state)
        c.button(x+24,y+505,"Continue curated conversation","solid")
    else:
        for i,(state,title,desc) in enumerate(rows):
            top=y+90+i*88
            c.box(x+24,top,w-48,75,"#F5F6FA" if i%2 else "#EFF3F7",6)
            c.tag(x+38,top+14,state)
            c.text(x+146,top+13,title,19,TEXT,ui.BOLD)
            c.paragraph(x+146,top+40,w-202,desc,16,SOFT,step=21)
        actions={"cull":"Preview next turn","context":"Inspect exact packet",
                 "independent":"Preview reviewer inputs"}
        c.button(x+24,y+494,actions[kind],"solid")
        if kind=="cull":
            c.button(x+212,y+494,"Undo selection")
        if kind=="independent":
            c.text(x+24,y+549,"Review binds to b83e219. Later edits mark it stale.",15,SOFT)

def evidence(c,s,root,host):
    x,y,w=201,829,779
    c.border(x,y,w,144)
    c.text(x+19,y+14,"CURRENT SOURCE",12,VIOLET,ui.BOLD)
    c.text(x+19,y+36,s["pin"],19,TEXT,ui.BOLD)
    if s["comparable"]:
        ins=s["inspector"]
        desc=ins["description"]
        action=ins["action"]
    else:
        desc={"VS Code":"Selection from the active editor, with its dirty-buffer state and source revision.",
              "Orca ADE":"Selected worktree and terminal reference. Open the worktree to check the live diff."}.get(
              host,"The selected source is available to inspect, pin, or include in the next message.")
        action="Inspect source"
    bottom=c.paragraph(x+19,y+66,w-50,desc,15,SOFT,step=20)
    if bottom>y+114:
        raise ValueError(f"Source description too long: {s['id']}")
    c.text(x+19,y+115,action+"  →",15,GREEN,ui.BOLD)
    c.text(x+473,y+116,"Indexed evidence   /   "+root,14,SOFT)

def conversation(c,s,state):
    _,root,agent,_=profile(s)
    x,y,w,h=1001,220,654,753
    c.border(x,y,w,h)
    c.box(x+1,y+1,w-2,6,VIOLET,2)
    c.text(x+21,y+23,"Agent conversation",23,TEXT,ui.BOLD)
    selector_width=c.button(x+w-199,y+18,agent+"     ","tint",16)
    px=x+w-214+selector_width
    c.draw.line([(px-5,y+32),(px,y+37),(px+5,y+32)],fill=VIOLET,width=2)
    c.text(x+21,y+65,"CLI root",14,SOFT)
    c.text(x+85,y+64,root+"    ·    "+("docs-v2" if int(s["id"][:2])>32 else "parser-trace" if root=="Importer" else "payout-v2"),15,TEXT,ui.MONO)
    c.line(x+20,y+95,x+w-20,y+95,EDGE)
    c.text(x+22,y+111,"Conversation",15,VIOLET,ui.BOLD)
    c.text(x+152,y+111,"Context",15,SOFT)
    c.text(x+239,y+111,"Tool activity",15,SOFT)
    c.text(x+489,y+111,"Curate messages",15,VIOLET,ui.BOLD)
    c.line(x+20,y+139,x+w-20,y+139,EDGE)
    c.box(x+21,y+137,102,3,VIOLET)
    if state == "quiet":
        c.text(x+24,y+173,"Current screen context",19,TEXT,ui.BOLD)
        c.text(x+24,y+211,"Available when you send a message or request options.",16,SOFT)
        for i,(name,val) in enumerate((("Screen skill",s["skill"]),("Indexed selection",s["pin"]),
                                       ("MCP read",s["tool"]),("Hook context",HOOKS[s["area"]]))):
            top=y+256+i*51
            c.text(x+24,top,name,15,SOFT)
            c.paragraph(x+180,top,w-212,val,16,TEXT,ui.BOLD,21)
            c.line(x+24,top+31,x+w-24,top+31,EDGE)
        c.dot(x+31,y+499,4,GREEN)
        c.text(x+45,y+489,"Ready for your message",17,TEXT,ui.BOLD)
        c.text(x+24,y+524,"No message sent for this view.",15,SOFT)
    elif state == "options":
        c.box(x+w-176,y+155,152,32,LILAC,10)
        c.text(x+w-161,y+164,"Propose Options",15,VIOLET,ui.BOLD)
        c.text(x+24,y+206,agent,17,TEXT,ui.BOLD)
        c.text(x+24,y+235,"Read "+s["tool"]+"  ·  "+s["pin"],15,SOFT)
        for i,(title,detail) in enumerate(s["options"]):
            top=y+269+i*116
            c.border(x+22,top,w-44,104,"#F7F6FE")
            c.text(x+37,top+14,title,18,TEXT,ui.BOLD)
            c.paragraph(x+37,top+43,w-87,detail,16,SOFT,step=21)
            c.text(x+37,top+80,"Use in draft",14,VIOLET,ui.BOLD)
        c.text(x+24,y+518,"Suggestions only. Choose one or write your own request.",15,SOFT)
    else:
        request,activity,reply,evidence_ref = DIRECT[int(s["id"][:2])]
        c.border(x+82,y+157,w-105,89,LILAC)
        c.text(x+97,y+170,"You",14,VIOLET,ui.BOLD)
        c.paragraph(x+97,y+196,w-140,request,17,TEXT,step=23)
        c.text(x+24,y+269,agent,18,TEXT,ui.BOLD)
        c.paragraph(x+24,y+305,w-53,reply,18,TEXT,step=27)
        c.border(x+22,y+414,w-44,107,"#F2F6F5")
        c.text(x+36,y+428,"TOOL ACTIVITY",12,GREEN,ui.BOLD)
        c.paragraph(x+36,y+453,w-80,activity,16,TEXT,step=22)
        c.text(x+36,y+492,evidence_ref,14,SOFT)
    cy=y+559
    c.border(x+18,cy,w-36,142)
    c.text(x+32,cy+15,"Message "+agent+" about this screen…",18,SOFT)
    c.text(x+32,cy+55,"+  Attach source",14,VIOLET,ui.BOLD)
    c.button(x+32,cy+90,"Propose Options","line")
    c.button(x+w-112,cy+90,"Send","solid")
    c.text(x+22,y+721,"Native CLI permissions   •   "+HOOKS[s["area"]],14,SOFT)

def frame(s,state):
    c=Frame()
    host,root,_,_=profile(s)
    c.hosts(s)
    if s["comparable"]:
        c.image.paste(baseline_canvas(s),(201,220))
    else:
        new_canvas(c,s,host)
    evidence(c,s,root,host)
    conversation(c,s,state)
    c.text(202,997,"AIRK Workbench   /   "+host,14,SOFT)
    c.text(1350,997,"Design alternative  ·  illustrative data",14,SOFT)
    return c.image

def image_name(s,state):
    return f"{s['id']}-{state}.png"

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only",action="store_true")
    parser.add_argument("--screen")
    args=parser.parse_args()
    items=[s for s in load_screens() if not args.screen or s["id"]==args.screen]
    if not items:
        parser.error("Unknown screen ID")
    for s in items:
        for state in states_for(s):
            image=frame(s,state)
            if not args.check_only:
                image.save(DEST/"images"/image_name(s,state))
    print(f"{sum(len(states_for(s)) for s in items)} screen states {'checked' if args.check_only else 'rendered'}")

if __name__=="__main__":
    main()
