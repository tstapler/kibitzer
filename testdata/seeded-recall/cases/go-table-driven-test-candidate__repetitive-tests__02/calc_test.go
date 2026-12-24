package calc

import "testing"

func TestSlugifyPlain(t *testing.T) {
	if got := Slugify("hello"); got != "hello" {
		t.Fatalf("got %q, want %q", got, "hello")
	}
}

func TestSlugifySpaces(t *testing.T) {
	if got := Slugify("hello big world"); got != "hello-big-world" {
		t.Fatalf("got %q, want %q", got, "hello-big-world")
	}
}

func TestSlugifyUpper(t *testing.T) {
	if got := Slugify("HELLO World"); got != "hello-world" {
		t.Fatalf("got %q, want %q", got, "hello-world")
	}
}

func TestSlugifyTrim(t *testing.T) {
	if got := Slugify("  padded  "); got != "padded" {
		t.Fatalf("got %q, want %q", got, "padded")
	}
}

func TestSlugifyEmpty(t *testing.T) {
	if got := Slugify(""); got != "" {
		t.Fatalf("got %q, want %q", got, "")
	}
}
