package shapes

type Square struct{ Shape }

func (Square) Kind() string { return "square" }
func (Square) Sides() int   { return 4 }

type Tri struct{ Shape }

func (Tri) Kind() string { return "triangle" }
func (Tri) Sides() int   { return 3 }
