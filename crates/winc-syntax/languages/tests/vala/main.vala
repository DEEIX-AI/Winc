namespace Demo {
    /* block comment */
    public errordomain ParseError {
        INVALID
    }

    public class Counter : Object {
        private int value = 0x10;
        public signal void changed (int next);

        public string format_msg (string label) throws ParseError {
            // line comment
            var count = 1.5f;
            var flags = 10LU;
            var ch = '\n';
            var greeting = @"$$hello $label ($(int.parse("1")))";
            var raw = """multiline
text""";
            if (value < 0) {
                throw new ParseError.INVALID ("bad\n");
            }
            return greeting + raw;
        }
    }
}
