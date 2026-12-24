package alerts

import "fmt"

type Reading struct {
	Sensor string
	Temp   float64
	Humid  float64
	Valid  bool
}

// Notify emits alert lines for a sensor reading.
func Notify(r Reading, emit func(string)) {
	if r.Valid && (r.Temp > 38.5 || r.Temp < -5) && r.Humid > 0.6 {
		emit(fmt.Sprintf("sensor %s out of range: %.1fC", r.Sensor, r.Temp))
		emit(fmt.Sprintf("humidity %.0f%% may cause damage", r.Humid*100))
	}
}
