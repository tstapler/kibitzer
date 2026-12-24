package calc

import "testing"

func TestSlugify(t *testing.T) {
	for in, want := range map[string]string{
		"hello":           "hello",
		"hello big world": "hello-big-world",
		"HELLO World":     "hello-world",
		"  padded  ":      "padded",
		"":                "",
	} {
		if got := Slugify(in); got != want {
			t.Errorf("Slugify(%q) = %q, want %q", in, got, want)
		}
	}
}
