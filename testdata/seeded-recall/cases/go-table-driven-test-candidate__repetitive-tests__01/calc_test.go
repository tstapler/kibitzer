package calc

import "testing"

func TestAddZero(t *testing.T) {
	got := Add(0, 0)
	if got != 0 {
		t.Errorf("Add(%d, %d) = %d, want %d", 0, 0, got, 0)
	}
}

func TestAddSmall(t *testing.T) {
	got := Add(1, 2)
	if got != 3 {
		t.Errorf("Add(%d, %d) = %d, want %d", 1, 2, got, 3)
	}
}

func TestAddNegative(t *testing.T) {
	got := Add(-4, -5)
	if got != -9 {
		t.Errorf("Add(%d, %d) = %d, want %d", -4, -5, got, -9)
	}
}

func TestAddMixed(t *testing.T) {
	got := Add(10, -3)
	if got != 7 {
		t.Errorf("Add(%d, %d) = %d, want %d", 10, -3, got, 7)
	}
}

func TestAddLarge(t *testing.T) {
	got := Add(1000000, 2000000)
	if got != 3000000 {
		t.Errorf("Add(%d, %d) = %d, want %d", 1000000, 2000000, got, 3000000)
	}
}

func TestAddIdentity(t *testing.T) {
	got := Add(42, 0)
	if got != 42 {
		t.Errorf("Add(%d, %d) = %d, want %d", 42, 0, got, 42)
	}
}
