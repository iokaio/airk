# SPDX-License-Identifier: Apache-2.0
"""Shared drawing primitives for the AIRK Workbench v2 screen mocks."""

from functools import lru_cache
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

WIDTH, HEIGHT = 1480, 940
INK = "#172C32"
MUTED = "#465D63"
LIGHT = "#D3DEDA"
PAPER = "#FFFFFF"
CANVAS = "#F2F5F2"
PANEL = "#E9F0EC"
DARK = "#173538"
TEAL = "#006F60"
MINT = "#DDF2E8"
GOLD = "#80541B"
SAND = "#FFF0CD"
RED = "#914335"
BLUSH = "#FAE6DD"
BLUE = "#315C83"
ICE = "#E5EEF5"
GRAY = "#58646B"
FOG = "#EEF1F2"
MONO = "mono"
BOLD = "bold"
REG = "regular"

FONT_SETS = {
    REG: ("C:/Windows/Fonts/segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
    BOLD: ("C:/Windows/Fonts/segoeuib.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
    MONO: ("C:/Windows/Fonts/consola.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
}


@lru_cache(maxsize=None)
def font(size, face):
    for candidate in FONT_SETS[face]:
        if Path(candidate).is_file():
            return ImageFont.truetype(candidate, size)
    raise RuntimeError(f"Install a font listed for {face} in FONT_SETS")


def colors(label):
    if label in {"Open", "Unknown", "At risk", "Candidate", "Uncovered", "Unavailable",
                 "Historical", "Superseded", "Disputed", "Expires", "Redacted"}:
        return GOLD, SAND
    if label in {"Verified", "Observed", "Passed", "Selected", "Preferred", "Covered",
                 "Included", "In scope", "Accepted", "Reviewed", "Enabled", "Durable",
                 "On", "Ready", "Connected", "Running", "Resolved"}:
        return TEAL, MINT
    if label in {"Reverted", "Excluded", "Off", "Stopped"}:
        return GRAY, FOG
    return BLUE, ICE


class Canvas:
    def __init__(self):
        self.image = Image.new("RGB", (WIDTH, HEIGHT), CANVAS)
        self.draw = ImageDraw.Draw(self.image)

    def box(self, x, y, w, h, fill, radius=0, outline=None, stroke=1):
        self.draw.rounded_rectangle((x, y, x + w - 1, y + h - 1), radius,
                                    fill=fill, outline=outline, width=stroke)

    def line(self, x1, y1, x2, y2, color=LIGHT, stroke=1):
        self.draw.line((x1, y1, x2, y2), fill=color, width=stroke)

    def dot(self, x, y, r, fill, outline=None, stroke=1):
        self.draw.ellipse((x-r, y-r, x+r, y+r), fill=fill, outline=outline, width=stroke)

    def text(self, x, y, value, size=17, color=INK, face=REG):
        self.draw.text((round(x), round(y)), str(value), font=font(size, face),
                       fill=color, anchor="lt")

    def measure(self, value, size=17, face=REG):
        return self.draw.textlength(str(value), font=font(size, face))

    def wrap(self, value, width, size=17, face=REG):
        lines = []
        for para in value.split("\n"):
            words = para.split()
            line = ""
            for word in words:
                trial = f"{line} {word}".strip()
                if line and self.measure(trial, size, face) > width:
                    lines.append(line)
                    line = word
                else:
                    line = trial
                if self.measure(line, size, face) > width:
                    raise ValueError(f"Word too wide for {width}px: {line}")
            lines.append(line)
        return lines

    def paragraph(self, x, y, width, value, size=17, color=MUTED, face=REG, step=None):
        step = step or size + 8
        for line in self.wrap(value, width, size, face):
            if line:
                self.text(x, y, line, size, color, face)
            y += step
        return y

    def pill(self, x, y, label, ink=None, fill=None):
        default_ink, default_fill = colors(label)
        width = int(self.measure(label, 14, BOLD)) + 24
        self.box(x, y, width, 27, fill or default_fill, 12)
        self.text(x + 12, y + 7, label, 14, ink or default_ink, BOLD)
        return width

    def arrow(self, x, y, color, size=13):
        self.line(x, y, x+size, y, color, 2)
        self.line(x+size-5, y-5, x+size, y, color, 2)
        self.line(x+size-5, y+5, x+size, y, color, 2)

    def icon(self, name, x, y, color):
        # Coordinates are relative to a 20 px navigation grid.
        def seg(*points):
            points = [(x+px, y+py) for px, py in points]
            self.draw.line(points, fill=color, width=2)
        if name == "Search":
            self.dot(x+7, y+7, 5, None, color, 2)
            seg((11,11),(16,16))
        elif name == "Guide":
            seg((1,3),(8,2),(9,4),(9,16),(7,14),(1,15),(1,3))
            seg((9,4),(12,2),(17,3),(17,15),(12,14),(9,16))
        elif name == "Evidence":
            seg((4,1),(14,1),(14,12),(4,12),(4,1))
            seg((1,5),(1,16),(11,16))
        elif name == "Briefs":
            seg((2,2),(12,2),(16,6),(16,16),(2,16),(2,2))
            seg((5,9),(12,9))
            seg((5,12),(11,12))
        elif name == "Activity":
            seg((0,10),(4,10),(7,3),(10,15),(13,8),(17,8))
        elif name == "Reports":
            seg((2,1),(15,1),(15,16),(2,16),(2,1))
            for line_y in (5,8,11):
                seg((5,line_y),(12,line_y))
        elif name == "MCP":
            seg((5,4),(1,9),(5,14))
            seg((12,4),(16,9),(12,14))
        elif name == "Assignments":
            for left in (1,8):
                self.box(x+left,y+2,5,13,None,1,color)
            self.line(x+16,y+3,x+16,y+12,color,2)
        else:
            for line_y in (2,8,14):
                seg((2,line_y),(15,line_y))

    def chrome(self, s):
        self.box(0,0,WIDTH,55,PAPER)
        self.line(0,54,WIDTH,54,LIGHT)
        self.box(0,0,206,HEIGHT,DARK)
        for dx, dy, width in ((0,8,10),(7,0,10),(14,8,10)):
            self.box(22+dx,21+dy,width,10,"#80D6A9",3)
        self.text(59,20,"AIRK",23,"#F7FAF7",BOLD)
        self.text(233,19,"Workbench",18,INK,BOLD)
        self.line(348,14,348,40,LIGHT)
        self.icon("Assignments",371,19,MUTED)
        self.text(399,20,"Treasury workspace",16,MUTED)
        self.dot(1256,28,4,TEAL)
        self.text(1269,20,"Local workspace",14,MUTED)
        self.dot(1440,27,17,PANEL)
        self.text(1432,21,"JR",12,TEAL,BOLD)

        items = [("WORKSPACE", ["Guide","Search","Evidence","Briefs"]),
                 ("SUPERVISION",["Activity","Reports","Assignments"]),
                 ("ACCESS",["MCP","Records"])]
        labels = {"Guide":"Workflow guide","Search":"Search","Evidence":"Evidence desk",
                  "Briefs":"Briefs","Activity":"Run activity","Reports":"Change reports",
                  "Assignments":"Assignments","MCP":"Query records","Records":"Local records"}
        y=92
        for group, keys in items:
            self.text(21,y,group,12,"#A6C1B9",BOLD)
            y+=24
            for key in keys:
                selected=key==s["area"]
                if selected:
                    self.box(10,y-4,186,37,"#29534F",6)
                    self.box(10,y+4,3,21,"#91E6B4",2)
                tint="#E4F5EB" if selected else "#C4D6D1"
                self.icon(key,23,y+6,tint)
                self.text(53,y+5,labels[key],16,tint,BOLD if selected else REG)
                y+=40
            y+=22
        self.line(20,820,186,820,"#335554")
        self.text(21,842,"ACTIVE WORK",12,"#A6C1B9",BOLD)
        self.text(21,867,"Payout CSV",17,"#F2F6F2",BOLD)
        self.text(21,900,"PAY-184",14,"#B4CAC3",MONO)

        self.text(236,79,"Payout CSV",15,MUTED)
        self.text(322,79,"/",15,"#8DA19A")
        self.text(342,79,labels[s["area"]],15,TEAL,BOLD)
        self.text(233,111,s["title"],40,INK,BOLD)
        self.paragraph(236,171,1185,s["subtitle"],18,MUTED)

        menus = {"Guide":["Workflow","Stage detail","Saved recipes"],
                 "Search":["Search results","Pinned evidence"],
                 "Evidence":["Reading paths","Comparisons","Impact","History"],
                 "Briefs":["Compose","Recipient preview","Issued versions","Follow-up"],
                 "Activity":["Activity stream","Observer coverage"],
                 "Reports":["Report","Authority","Audience preview"],
                 "Assignments":["Assignments","Handoffs"],
                 "MCP":["find_work","read_work","trace_change"],
                 "Records":["Storage and retention","Backups"]}
        nav = s.get("tabs", menus[s["area"]])
        page=int(s["id"][:2])
        active=s.get("active",{1:0,11:0,12:1,13:2,14:0,15:1,16:2,17:0,18:1,19:1,
                               20:3,21:0,22:2,26:0,27:1,28:3,29:0,30:2}.get(page,1))
        self.line(234,241,1453,241,LIGHT)
        x=235
        for i,label in enumerate(nav):
            face=BOLD if i==active else REG
            self.text(x,212,label,16,TEAL if i==active else MUTED,face)
            width=int(self.measure(label,16,face))
            if i==active:
                self.box(x,238,width,3,TEAL,1)
            x+=width+36

        self.line(234,883,1453,883,LIGHT)
        self.text(235,903,"AIRK Workbench   /   Payout export",14,MUTED)
        self.text(1208,903,"Interface proposal · illustrative data",14,MUTED)

    def inspector(self, item):
        x,y,w,h=1035,264,419,593
        self.box(x,y,w,h,"#F9FCF9",12,LIGHT)
        self.box(x+1,y+10,4,40,TEAL,2)
        self.text(x+24,y+22,item["label"].upper(),13,TEAL,BOLD)
        cursor=self.paragraph(x+24,y+58,w-48,item["title"],26,INK,BOLD,33)
        cursor=self.paragraph(x+24,cursor+13,w-48,item["description"],18,MUTED,step=27)+20
        self.line(x+24,cursor,x+w-24,cursor,LIGHT)
        cursor+=19
        for label,val in item["details"]:
            self.text(x+24,cursor,label,14,MUTED)
            cursor=self.paragraph(x+24,cursor+22,w-48,val,17,INK,BOLD,23)+16
        button_y=y+h-68
        if cursor>button_y-6:
            raise ValueError(f"Inspector is too tall: {item['title']}")
        self.box(x+23,button_y,w-46,45,TEAL,6)
        self.text(x+40,button_y+13,item["action"],17,PAPER,BOLD)
        self.arrow(x+w-60,button_y+22,PAPER)
