package calc

import "testing"

func TestParseSecondsSeconds(t *testing.T) {
	got, err := ParseSeconds("45s")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if got != 45 {
		t.Errorf("got %d, want %d", got, 45)
	}
}

func TestParseSecondsMinutes(t *testing.T) {
	got, err := ParseSeconds("3m")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if got != 180 {
		t.Errorf("got %d, want %d", got, 180)
	}
}

func TestParseSecondsZero(t *testing.T) {
	got, err := ParseSeconds("0s")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if got != 0 {
		t.Errorf("got %d, want %d", got, 0)
	}
}

func TestParseSecondsLongMinutes(t *testing.T) {
	got, err := ParseSeconds("90m")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if got != 5400 {
		t.Errorf("got %d, want %d", got, 5400)
	}
}
