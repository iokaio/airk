# SPDX-License-Identifier: Apache-2.0
"""Draw the task-specific work card of each Workbench v2 screen mock."""

import argparse
import json
from pathlib import Path

from drawing import (BLUE, BOLD, CANVAS, DARK, FOG, GOLD, GRAY, ICE, INK, LIGHT,
                     MINT, MONO, MUTED, PANEL, PAPER, REG, SAND, TEAL, Canvas, colors)

ROOT = Path(__file__).resolve().parent
X, W, BOTTOM = 258, 731, 831


def small_note(c, text):
    lines=c.wrap(text,W-36,16)
    height=len(lines)*23+25
    top=BOTTOM-height
    c.box(X,top,W,height,"#EEF3ED",7)
    c.paragraph(X+17,top+12,W-36,text,16,MUTED,step=23)
    return top


def route_tiles(c,s,y,end):
    gutter=10
    width=(W-2*gutter)//3
    height=min(116,(end-y-2*gutter)//3)
    for i,(title,caption) in enumerate(s["body"]):
        x0=X+(i%3)*(width+gutter)
        y0=y+(i//3)*(height+gutter)
        chosen=i==s.get("selected",-1)
        c.box(x0,y0,width,height,MINT if chosen else "#F8FAF8",7,TEAL if chosen else LIGHT)
        c.text(x0+14,y0+13,f"{i+1:02}",14,TEAL if chosen else MUTED,MONO)
        c.text(x0+14,y0+39,title,21,INK,BOLD)
        c.text(x0+14,y0+71,caption,15,MUTED)
        if chosen:
            c.arrow(x0+width-31,y0+19,TEAL)


def compare(c,s,y,end):
    width=(W-14)//2
    for i,(role,title,excerpt,source,state) in enumerate(s["body"]):
        left=X+i*(width+14)
        c.box(left,y,width,end-y,"#F8FAF7" if i==0 else "#F2F8F4",8,LIGHT)
        c.box(left+1,y+1,width-2,4,"#7F9890" if i==0 else TEAL,1)
        c.text(left+18,y+22,role.upper(),13,MUTED,BOLD)
        point=c.paragraph(left+18,y+57,width-36,title,25,INK,BOLD,31)
        point=c.paragraph(left+18,point+17,width-36,excerpt,19,INK,step=29)
        source_y=end-120
        if point>source_y-10:
            raise ValueError(f"Comparison body too tall: {title}")
        c.line(left+18,source_y-12,left+width-18,source_y-12,LIGHT)
        c.paragraph(left+18,source_y,width-36,source,15,MUTED,step=21)
        c.pill(left+18,end-48,state)


def records(c,s,y,end):
    kind=s["kind"]
    if kind in {"query","search"}:
        c.box(X,y,W,52,"#F4F8F5",6,LIGHT)
        c.icon("MCP" if kind=="query" else "Search",X+13,y+17,TEAL)
        c.text(X+45,y+16,s["lead"],17,INK,REG)
        y+=70
    rows=s["body"]
    row_h=min(99,(end-y)//len(rows))
    for i,(ref,title,desc,status) in enumerate(rows):
        top=y+i*row_h
        chosen=i==s.get("selected",-1)
        if chosen:
            c.box(X,top,W,row_h-4,"#EAF5EE",7)
            c.box(X,top+7,3,row_h-18,TEAL,1)
        else:
            c.line(X,top+row_h-3,X+W,top+row_h-3,LIGHT)
        if kind=="checks":
            if ref=="ON":
                c.box(X+12,top+16,21,21,TEAL,4)
                c.draw.line([(X+16,top+26),(X+21,top+31),(X+29,top+20)],fill=PAPER,width=2)
            elif ref=="ADD":
                c.box(X+12,top+16,21,21,ICE,4,BLUE)
                c.line(X+17,top+26,X+28,top+26,BLUE,2)
                c.line(X+22,top+21,X+22,top+31,BLUE,2)
            else:
                c.box(X+12,top+16,21,21,PAPER,4,LIGHT)
            text_x=X+48
        else:
            c.box(X+12,top+14,53,30,PANEL,5)
            c.text(X+18,top+22,ref,14,TEAL,MONO)
            text_x=X+80
        tag_w=int(c.measure(status,14,BOLD))+24
        c.pill(X+W-tag_w-12,top+12,status)
        title_w=X+W-tag_w-25-text_x
        if c.measure(title,19,BOLD)>title_w:
            raise ValueError(f"List title overlaps status: {title}")
        c.text(text_x,top+15,title,19,INK,BOLD)
        tail=c.paragraph(text_x,top+45,X+W-text_x-18,desc,16,MUTED,step=21)
        if kind=="search":
            # Every result can join the context of the next turn.
            action="In context" if chosen else "+ Add to context"
            aw=c.measure(action,14,BOLD)
            c.text(X+W-aw-14,top+50,action,14,TEAL,BOLD)
            if chosen:
                ax=X+W-aw-34
                c.draw.line([(ax,top+58),(ax+4,top+62),(ax+11,top+53)],fill=TEAL,width=2)
        if tail>top+row_h-1:
            raise ValueError(f"List detail overlaps next row: {title}")


def matrix(c,s,y,end):
    widths=(235,349,W-584)
    c.box(X,y,W,42,PANEL,5)
    left=X
    for w,label in zip(widths,s["columns"]):
        c.text(left+13,y+14,label,14,MUTED,BOLD)
        left+=w
    y+=46
    height=min(86,(end-y)//len(s["body"]))
    for i,(name,evidence,state) in enumerate(s["body"]):
        top=y+i*height
        if i%2==1:
            c.box(X,top,W,height,"#F8FAF8")
        c.paragraph(X+13,top+17,widths[0]-22,name,18,INK,BOLD,24)
        c.paragraph(X+widths[0]+13,top+18,widths[1]-22,evidence,17,MUTED,step=23)
        c.pill(X+widths[0]+widths[1]+12,top+12,state)
        c.line(X,top+height,X+W,top+height,LIGHT)


def route(c,s,y,end):
    flow=s["kind"]=="flow"
    rows=s["body"]
    step=min(108,(end-y)//len(rows))
    spine=X+(20 if flow else 76)
    for i,(label,title,detail,state) in enumerate(rows):
        top=y+i*step
        if i<len(rows)-1:
            dotted=rows[i+1][3] in {"Candidate","Open","Unknown"}
            for offset in range(0,step,8 if dotted else step):
                c.line(spine,top+21+offset,spine,top+21+min(step,offset+(4 if dotted else step)),LIGHT,2)
        tint,bg=colors(state)
        c.dot(spine,top+21,9,PAPER,tint,2)
        c.dot(spine,top+21,3,tint)
        if not flow:
            c.text(X,top+13,label,16,MUTED,MONO)
        lx=spine+25
        chosen=i==s.get("selected",-1)
        if chosen:
            c.box(lx-4,top,W-(lx-X)+4,step-5,"#EDF5EF",6)
        tx=lx+9
        next_y=top+10
        if flow:
            c.text(tx,next_y,label.upper(),12,TEAL,BOLD)
            next_y+=21
        c.text(tx,next_y,title,19,INK,BOLD)
        c.text(tx,next_y+29,detail,16,MUTED)
        tag_w=int(c.measure(state,14,BOLD))+24
        c.pill(X+W-tag_w-10,top+10,state)
        if tx+c.measure(title,19,BOLD)>X+W-tag_w-18:
            raise ValueError(f"Flow title overlaps the status: {title}")


def document(c,s,y,end):
    c.box(X,y,W,end-y,"#FBFCF8",6,LIGHT)
    c.box(X+1,y+1,5,end-y-2,"#779A86",2)
    ypos=y+20
    for i,(heading,body) in enumerate(s["body"]):
        c.text(X+24,ypos,heading.upper(),13,TEAL,BOLD)
        ypos=c.paragraph(X+24,ypos+24,W-52,body,18,INK,step=25)+16
        if i<len(s["body"])-1:
            c.line(X+24,ypos-5,X+W-24,ypos-5,LIGHT)
            ypos+=8
    if ypos-15>end:
        raise ValueError(f"Document body too tall: {s['id']}")



def compose(c,s,y,end):
    left=X
    for label in ("Investigate","Implement","Review"):
        chosen=label=="Implement"
        width=int(c.measure(label,16,BOLD))+36
        c.box(left,y,width,35,TEAL if chosen else PANEL,5)
        c.text(left+18,y+9,label,16,PAPER if chosen else MUTED,BOLD)
        left+=width+8
    cursor=y+55
    for heading,body in s["body"]:
        c.text(X,cursor,heading,15,MUTED,BOLD)
        cursor+=23
        lines=c.wrap(body,W-28,17)
        height=len(lines)*22+20
        c.box(X,cursor,W,height,PAPER,5,LIGHT)
        c.paragraph(X+12,cursor+9,W-28,body,17,INK,step=22)
        cursor+=height+13
    if cursor-13>end:
        raise ValueError("Brief editing fields exceed the panel")


def differences(c,s,y,end):
    width=(W-12)//2
    for i,(heading,body) in enumerate(s["body"]):
        x=X+i*(width+12)
        c.box(x,y,width,end-y,"#FAF7F2" if i==0 else "#EFF7F2",7,LIGHT)
        c.text(x+14,y+18,heading,17,INK,BOLD)
        c.line(x+14,y+49,x+width-14,y+49,LIGHT)
        pos=y+74
        for row in body.splitlines():
            unchanged=s["id"]=="20-evidence-history" and row in s["body"][1-i][1].splitlines()
            prefix=" " if unchanged else ("−" if i==0 else "+")
            c.text(x+14,pos,prefix,16,GOLD if i==0 else TEAL,MONO)
            pos=c.paragraph(x+35,pos,width-48,row,16,INK,MONO,25)+11
        if pos>end:
            raise ValueError(f"Revision text too tall: {heading}")


def performance(c,s,y,end):
    # All values below are illustrative measurements for the same fixed workload.
    label_x=X+6
    plot_x=X+145
    plot_w=W-240
    scale=10
    for tick in (0,2,4,6,8,10):
        xp=plot_x+plot_w*tick/scale
        c.line(xp,y+37,xp,y+219,LIGHT)
        c.text(xp-6,y+233,f"{tick}s",15,MUTED,MONO)
    for i,(label,value) in enumerate(s["body"]):
        yy=y+48+i*60
        c.text(label_x,yy+4,label,18,INK,BOLD)
        c.box(plot_x,yy,plot_w*value/scale,31,("#66877B",TEAL,"#C18B35")[i],4)
        c.text(plot_x+plot_w*value/scale+12,yy+5,f"{value:.1f} s",17,INK,BOLD)
    c.text(plot_x,y+274,"Median elapsed time • lower is better",16,MUTED)
    c.line(X,y+317,X+W,y+317,LIGHT)
    c.text(X+5,y+341,"2.3 s faster",22,TEAL,BOLD)
    c.text(X+207,y+346,"Candidate remains 1.1 s above the target.",17,MUTED)


def board(c,s,y,end):
    width=(W-20)//3
    for i,(lane,repo,actor,worktree,head,state) in enumerate(s["body"]):
        x=X+i*(width+10)
        tint,bg=(TEAL,MINT) if i==s.get("selected",-1) else (MUTED,PANEL)
        c.box(x,y,width,end-y,"#F6F8F5",7,LIGHT)
        c.box(x+1,y+1,width-2,4,tint,1)
        c.text(x+14,y+20,lane.upper(),14,tint,BOLD)
        c.box(x+10,y+57,width-20,end-y-78,PAPER,7,LIGHT)
        c.text(x+22,y+75,repo,21,INK,BOLD)
        cursor=c.paragraph(x+22,y+113,width-44,actor,16,MUTED,step=22)+24
        for field,value in [("Worktree",worktree),("Revision",head)]:
            c.text(x+22,cursor,field,13,MUTED,BOLD)
            c.text(x+22,cursor+20,value,16,INK,MONO)
            cursor+=63
        c.pill(x+22,end-70,state,ink=tint,fill=bg)


DRAW = {"guide":route_tiles,"compare":compare,"flow":route,"timeline":route,
        "matrix":matrix,"paper":document,"list":records,"diff":differences,
        "chart":performance,"search":records,"query":records,"checks":records,"board":board}


def render(s):
    c=Canvas()
    c.chrome(s)
    c.inspector(s["inspector"])
    c.box(234,264,779,593,PAPER,12,LIGHT)
    c.text(X,289,"Prompt editor" if s["id"]=="14-brief-composer" else s["panel"],25,INK,BOLD)
    if s["kind"] in {"query","search"}:
        lead="Search the permitted records and open a result to inspect its evidence." if s["kind"]=="query" else "Every root  ·  Payments spec   /   Exporter   /   Importer  ·  scored by local Qwen 4B"
    else:
        lead=s["lead"]
    y=c.paragraph(X,332,W,lead,17,MUTED,step=24)+19
    c.line(X,y-7,X+W,y-7,LIGHT)
    end=small_note(c,s["note"])-14 if "note" in s else BOTTOM
    if "secondary" in s:
        c.text(X,end-23,s["secondary"],16,TEAL,BOLD)
        end-=43
    painter=compose if s["id"]=="14-brief-composer" else DRAW[s["kind"]]
    if s["kind"]=="guide":
        # A role is a starting point. It orders the stages and hides nothing.
        c.text(X,y+19,"Start as",15,MUTED,BOLD)
        left=X+78
        for role in ("Architect","Developer","QA","Writer"):
            chosen=role==s.get("role","Developer")
            width=int(c.measure(role,15,BOLD))+30
            c.box(left,y+11,width,32,TEAL if chosen else PANEL,16)
            c.text(left+15,y+19,role,15,PAPER if chosen else MUTED,BOLD)
            left+=width+8
        y+=44
    painter(c,s,y+12,end)
    return c.image


def screens():
    result=[]
    for group in ("workflow","preparation","review","observations"):
        result.extend(json.loads((ROOT/f"{group}.json").read_text(encoding="utf-8")))
    ids=[s["id"] for s in result]
    if len(ids)!=len(set(ids)):
        raise ValueError("Screen IDs must be unique")
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only",action="store_true",help="render in memory and check layout")
    parser.add_argument("--screen",help="render one screen by its complete ID")
    args=parser.parse_args()
    items=screens()
    if args.screen:
        items=[s for s in items if s["id"]==args.screen]
        if not items:
            parser.error("Unknown screen ID")
    for s in items:
        try:
            image=render(s)
        except ValueError as exc:
            raise ValueError(f"{s['id']}: {exc}") from exc
        if not args.check_only:
            image.save(ROOT.parent/"images"/f"{s['id']}.png",format="PNG")
    print(f"{len(items)} screens {'checked' if args.check_only else 'rendered'}")


if __name__=="__main__":
    main()
