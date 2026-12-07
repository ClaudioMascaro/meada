// Package faithful: a promoted field, two helpers in a row, a variadic argument, a context and
// both trims, all in one client.
package faithful

import (
	"context"
	"fmt"
	"net/http"
	"strings"

	"example.com/client/config"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient(cfg *config.Config) *Client {
	return &Client{
		BaseURL:    cfg.ApiHost,
		HTTPClient: &http.Client{},
	}
}

func (c *Client) doRequest(ctx context.Context, method, path string, body interface{}, result interface{}, expectedStatus ...int) (int, error) {
	return c.doRequestWithClient(ctx, c.HTTPClient, method, path, body, result, expectedStatus...)
}

func (c *Client) doRequestWithClient(ctx context.Context, httpClient *http.Client, method, path string, body interface{}, result interface{}, expectedStatus ...int) (int, error) {
	baseURL := strings.TrimSuffix(c.BaseURL, "/")
	path = strings.TrimPrefix(path, "/")
	url := fmt.Sprintf("%s/%s", baseURL, path)
	req, err := http.NewRequestWithContext(ctx, method, url, nil)
	if err != nil {
		return 0, err
	}
	_, err = httpClient.Do(req)
	return 0, err
}

func (c *Client) GetApplication(ctx context.Context, id string) error {
	_, err := c.doRequest(ctx, http.MethodGet, fmt.Sprintf("/applications/%s", id), nil, nil, http.StatusOK)
	return err
}

func (c *Client) ListApplications(ctx context.Context) error {
	_, err := c.doRequest(ctx, http.MethodGet, "/applications", nil, nil, http.StatusOK)
	return err
}
