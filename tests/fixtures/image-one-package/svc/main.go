package main

import "net/http"

func orders(w http.ResponseWriter, r *http.Request) {}

func main() {
	http.HandleFunc("GET /orders/{id}", orders)
}
