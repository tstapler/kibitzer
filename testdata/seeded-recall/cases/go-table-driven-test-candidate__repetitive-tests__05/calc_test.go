package calc

import "testing"

func TestRectSmall(t *testing.T) {
	r := Rect{W: 2, H: 3}
	if r.Area() != 6 {
		t.Errorf("area = %d, want %d", r.Area(), 6)
	}
	if r.Perimeter() != 10 {
		t.Errorf("perimeter = %d, want %d", r.Perimeter(), 10)
	}
}

func TestRectSquare(t *testing.T) {
	r := Rect{W: 5, H: 5}
	if r.Area() != 25 {
		t.Errorf("area = %d, want %d", r.Area(), 25)
	}
	if r.Perimeter() != 20 {
		t.Errorf("perimeter = %d, want %d", r.Perimeter(), 20)
	}
}

func TestRectDegenerate(t *testing.T) {
	r := Rect{W: 0, H: 9}
	if r.Area() != 0 {
		t.Errorf("area = %d, want %d", r.Area(), 0)
	}
	if r.Perimeter() != 18 {
		t.Errorf("perimeter = %d, want %d", r.Perimeter(), 18)
	}
}
