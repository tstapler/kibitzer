package alerts

import "fmt"

type Reading struct {
	Sensor string
	Temp   float64
	Humid  float64
	Valid  bool
}

func isDangerous(r Reading) bool {
	extremeTemp := r.Temp > 38.5 || r.Temp < -5
	return r.Valid && extremeTemp && r.Humid > 0.6
}

func describe(r Reading) []string {
	return []string{
		fmt.Sprintf("sensor %s out of range: %.1fC", r.Sensor, r.Temp),
		fmt.Sprintf("humidity %.0f%% may cause damage", r.Humid*100),
	}
}

// Notify emits alert lines for a sensor reading.
func Notify(r Reading, emit func(string)) {
	if isDangerous(r) {
		for _, line := range describe(r) {
			emit(line)
		}
	}
}
