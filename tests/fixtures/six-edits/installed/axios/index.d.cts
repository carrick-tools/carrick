// Only the `exports` map names this file. `moduleResolution: node` reads no
// `exports`, so a program that reads it has resolved axios another way, and
// every response here is `unknown`.
declare namespace axios {
  interface AxiosInstance {
    get<T = any>(url: string): Promise<{ data: unknown }>;
    create(config?: object): AxiosInstance;
  }
}
declare const axios: axios.AxiosInstance;
export = axios;
