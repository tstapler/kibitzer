package geo

func Contains(minLat, maxLat, minLon, maxLon, lat, lon float64) bool {
	return lat >= minLat && lat <= maxLat && lon >= minLon && lon <= maxLon
}

func Area(minLat, maxLat, minLon, maxLon float64) float64 {
	return (maxLat - minLat) * (maxLon - minLon)
}

func CenterLat(minLat, maxLat, minLon, maxLon float64) float64 {
	return (minLat + maxLat) / 2
}

func CenterLon(minLat, maxLat, minLon, maxLon float64) float64 {
	return (minLon + maxLon) / 2
}

func Expand(minLat, maxLat, minLon, maxLon, by float64) (float64, float64, float64, float64) {
	return minLat - by, maxLat + by, minLon - by, maxLon + by
}
