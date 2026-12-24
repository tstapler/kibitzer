package sensor

type Sensor struct {
	Raw   float64
	Gain  float64
	Bias  float64
	Label string
}

func (s *Sensor) Reading() float64 {
	v := s.Raw*s.Gain + s.Bias
	if v < 0 {
		v = 0
	}
	return v
}
