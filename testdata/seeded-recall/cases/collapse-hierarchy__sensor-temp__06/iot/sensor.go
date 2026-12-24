package iot

type Sensor struct {
	ID  string
	val float64
}

func (s *Sensor) Read() float64 { return s.val }
