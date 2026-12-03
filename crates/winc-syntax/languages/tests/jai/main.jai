#import "Basic";

Point :: struct {
    x, y: float;
}

identity :: (value: $T) -> T {
    return value;
}

main :: () {
    /* outer
       /* inner */ still a comment */
    text := #string END
// literal text
END;
    n := identity(0x2a);
    if n > 0 then print("% %\n", n, text); // line comment
}
