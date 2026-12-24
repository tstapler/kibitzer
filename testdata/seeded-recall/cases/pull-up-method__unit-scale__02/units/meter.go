package units

import "math"

type Meter struct{ Unit }

func (m *Meter) Convert(v float64) float64 { return v * m.Factor }
func (m *Meter) Round(v float64) float64   { return math.Round(v*100) / 100 }
func (m *Meter) Symbol() string            { return "m" }
