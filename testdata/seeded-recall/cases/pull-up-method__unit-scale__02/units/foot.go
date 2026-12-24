package units

import "math"

type Foot struct{ Unit }

func (f *Foot) Convert(v float64) float64 { return v * f.Factor }
func (f *Foot) Round(v float64) float64   { return math.Round(v*100) / 100 }
func (f *Foot) Symbol() string            { return "ft" }
