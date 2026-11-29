package client

import (
	"net/http"
	"os"
)

func Orders() (*http.Response, error) {
	return http.Get(os.Getenv("ORDERS_URL") + "/orders/1")
}
