package calc

import "testing"

func TestClampBelow(t *testing.T) {
	if got := Clamp(-5, 0, 10); got != 0 {
		t.Errorf("Clamp(-5, 0, 10) = %d, want 0", got)
	}
}

func TestClampAbove(t *testing.T) {
	if got := Clamp(50, 0, 10); got != 10 {
		t.Errorf("Clamp(50, 0, 10) = %d, want 10", got)
	}
}

func TestClampInside(t *testing.T) {
	if got := Clamp(7, 0, 10); got != 7 {
		t.Errorf("Clamp(7, 0, 10) = %d, want 7", got)
	}
}
