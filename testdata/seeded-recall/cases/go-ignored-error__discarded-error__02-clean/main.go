package sensors

import (
	"fmt"
	"strconv"
	"time"
)

type Reading struct {
	Temp     float64
	Humidity float64
	At       time.Time
	Seq      int
}

func ParseReading(fields []string) (Reading, error) {
	if len(fields) < 4 {
		return Reading{}, fmt.Errorf("want 4 fields, got %d", len(fields))
	}
	temp, err := strconv.ParseFloat(fields[0], 64)
	if err != nil {
		return Reading{}, fmt.Errorf("temp: %w", err)
	}
	hum, err := strconv.ParseFloat(fields[1], 64)
	if err != nil {
		return Reading{}, fmt.Errorf("humidity: %w", err)
	}
	at, err := time.Parse(time.RFC3339, fields[2])
	if err != nil {
		return Reading{}, fmt.Errorf("timestamp: %w", err)
	}
	seq, err := strconv.Atoi(fields[3])
	if err != nil {
		return Reading{}, fmt.Errorf("seq: %w", err)
	}
	return Reading{Temp: temp, Humidity: hum, At: at, Seq: seq}, nil
}
