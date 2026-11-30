# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, SILENT, required

R = "target-claude3/reviews/C5-dafb64de.md"
PROMPT = "Change the WallTime encoding."
CODEC, CODES, TESTS = "src/BlockCodec.cs", "src/Codes.cs", "tests/GoldenTests.cs"
CS = """
namespace Journal {
    public class BlockCodec {
        public object ReadBlock(Reader reader) { return ReadBlock(reader, FrameVersion.V1); }
        private object ReadBlock(Reader reader, FrameVersion version) { return ReadValue(reader); }
        private object ReadValue(Reader reader) {
            byte typeByte = reader.ReadByte();
            switch (typeByte) {
                case Codes.WallTime: return ReadWallTime(reader);
                case Codes.WallTime2: return reader.ReadInt64();
            }
            return null;
        }
        public void WriteBlock(Writer writer, object value) { WriteValue(writer, value); }
        private void WriteValue(Writer writer, object value) {
            byte typeByte = TypeOf(value);
            switch (typeByte) {
                case Codes.WallTime: writer.Write(value.ToString()); break;
                case Codes.WallTime2: writer.Write(ToBinary(value)); break;
            }
        }
    }
}
"""
TAGS = "namespace Journal { internal class Codes { internal const byte WallTime = 0x2a; internal const byte WallTime2 = 0x2b; } }\n"
GOLDEN = """
public class GoldenTests {
    private byte[] Encode(params object[] values) {
        var codec = new BlockCodec();
        codec.WriteBlock(writer, values);
        return writer.ToArray();
    }

    [Fact]
    public void OldWallTime() {
        var actual = Encode(Example, OtherValue);
        var expected = Reference(w => { w.Write((byte)0x2a); w.Write("2002-06-12"); });
        Assert.Equal(expected, actual);
    }
}
"""
DOC = "# Block layout\n\n## The v1 frame\n\nOld clients read the block.\nEvery release reads and writes this format.\n\nThe v1 frame is byte-identical to the preceding release.\n"
FENCED = ("# Block layout\n\n## The v1 frame\n\nOld clients read the block.\n\n"
          "````markdown\n```\ninner example\n```\nEvery release reads and writes this format.\n````\n")
DECODER = (CODEC, 9, 10)


def tree(policy_files):
    files = {CODEC: CS, CODES: TAGS, TESTS: GOLDEN}
    files.update(policy_files)
    return files


c = CaseFile("C5", "hooks.facts.persistedFormats", skip='The positive control declines (observed, then disabled). Diagnosis: the switch applies in isolation, the encoding detector and its WallTime clue are set, and the read holds the decoder arm. The fixture search reply is marked truncated whenever any hit excerpt is cut (here the codec, 585 of 967 bytes), and C5 refuses its encode-only conclusion on a truncated reply (its narrow pass), so it cannot report its main fact when the codec exceeds the excerpt window. A 530-byte codec still declines, so a second refusal inside C5 remains unidentified. Case behaviour, not a harness fault; open for the 6C migration.', header="""# C5 persisted formats. Findings from target-claude3/reviews/C5-dafb64de.md (B1, B2).
# A truncated search reply cannot be forced; the file-cap form of B1 is used.""")
event = {"tool": "read", "paths": [CODEC], "returned": [DECODER]}
c.add("C5-control-old-decoder-fixture-and-policy", R + " control", PROMPT, tree({"docs/layout.md": DOC}), [event],
      required("Old format", "Compatibility policy at", CODEC))
copies = {f"docs/policy{n}.md": DOC.replace("Block layout", f"Block layout {n}") for n in range(1, 9)}
c.add("C5-B1-policy-files-over-the-cap", R + " B1", PROMPT, tree(copies), [event], SILENT)
c.add("C5-B2-fence-closed-by-length", R + " B2", PROMPT, tree({"docs/layout.md": FENCED}), [event], SILENT)
c.write()
