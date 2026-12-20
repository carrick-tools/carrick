export interface AxiosRequestConfig<D = any> {
  baseURL?: string;
  url?: string;
  method?: string;
  params?: any;
  data?: D;
}
export interface AxiosResponse<T = any, D = any> {
  data: T;
  status: number;
  config: AxiosRequestConfig<D>;
}
export class Axios {
  constructor(config?: AxiosRequestConfig);
  get<T = any, R = AxiosResponse<T>, D = any>(url: string, config?: AxiosRequestConfig<D>): Promise<R>;
  post<T = any, R = AxiosResponse<T>, D = any>(url: string, data?: D, config?: AxiosRequestConfig<D>): Promise<R>;
}
export interface AxiosInstance extends Axios {
  <T = any, R = AxiosResponse<T>, D = any>(config: AxiosRequestConfig<D>): Promise<R>;
}
export interface AxiosStatic extends AxiosInstance {
  create(config?: AxiosRequestConfig): AxiosInstance;
}
declare const axios: AxiosStatic;
export default axios;
